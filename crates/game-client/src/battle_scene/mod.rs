//! Platform-neutral (Native + WASM) 5v5/10v10 Diagonal Turn-Based Battle Scene,
//! 10-Slot Artifact Dock, Class Skill Command Panel & Sequential `BattleEvent` Playback Engine.

mod battle_mech_fx;
mod capture_fx;
pub mod choreo_compiler;
mod commands;
pub mod director;
mod director_bridge;
mod director_callout;
mod director_vfx_sync;
mod dispatch_cast;
mod dispatch_combat;
mod dispatch_status;
mod dojo;
mod draws;
pub mod hit_feedback;
pub mod local_hitstop;
mod pet_passive_fx;
mod pet_skill_lookup;
mod playback;
mod pre_aim;
pub mod replay;
pub mod replay_stats;
mod talent_mods;
mod types;

pub use replay::{BattleReplayArchive, RecordedTurn, ReplayPlaybackState};
pub use replay_stats::{
    accumulate_turn_tactical_stats, evaluate_side_win_prob_pct, MatchTacticalStats,
    SideTacticalTotals,
};

pub use battle_mech_fx::medicine_category_visuals;
pub use capture_fx::{capture_tool_display_name, format_captured_pet_label, EscrowedCaptureNotice};
pub use choreo_compiler::{
    compile_turn_choreography, flatten_sequence_events, ActionSequence, ActionSequenceKind,
    ImpactBeat, ReactionKind, ReactionSubBeat,
};
pub use director::{
    compute_timing_profile, create_director_state, director_action_progress, director_active_phase,
    director_active_sequence, director_effective_duration_sec, director_total_base_duration_sec,
    effective_speed_multiplier, phase_bounds, profile_total_sec, step_director, with_speed_preset,
    ActionPhase, ActionTimingProfile, DirectorCue, DirectorState, PlaybackSpeedPreset,
    ScheduledSequence, MELEE_HIT_FRAME_DELAY_SEC,
};
pub use director_vfx_sync::{resolve_cast_anim_clip, resolve_melee_attack_clip};
pub use dispatch_status::resolve_action_skipped_feedback;
pub use hit_feedback::{
    resolve_hit_reaction, HitFeedbackTier, HitReactionPlan, UnitSquashMap, UnitSquashSpring,
};
pub use local_hitstop::{
    classify_impact_tier, is_heavy_single_skill, ImpactMatrixSpec, ImpactTier, UnitHitstopEntry,
    UnitHitstopMap, HIT_VIBRATION_BASE_AMP, HIT_VIBRATION_FREQ_HZ,
};
pub use pet_passive_fx::{
    resolve_pet_passive_feedback, PassiveFxPattern, PetPassiveFeedbackSpec,
    ALL_24_PET_PASSIVE_TRIGGERS,
};
pub use pet_skill_lookup::{
    resolve_any_skill_kind, resolve_any_skill_name, resolve_any_skill_spec,
};
pub(crate) use draws::vfx_to_sfx;
pub use talent_mods::compute_skill_talent_modifiers;
pub use types::*;

use crate::assets::audio_runtime::BattleSfxCue;

use std::collections::{BTreeMap, HashMap, HashSet};

use game_data::{ClassId, GameData};
use shared_proto::{
    ArtifactSlotSnapshot, AutoCombatPreset, BattleSide, BattleSnapshot, BattleUnitSnapshot,
    CharSnapshot, MedicineStack, PetSnapshot, ServerMsg, UnitRef,
};

use crate::anim_blend::UnitAnimStateMachine;
use crate::battle_camera::{BattleCameraRig, DelayedSfxQueue, UnitHitFlash};
use crate::catalog::AssetCatalog;
use crate::vfx_choreo::{
    ActiveArtifactManifestation, DirectedParticlePool, ImpactSparkAndAfterimageManager,
    SkillVfxChoreographer, WeaponTrailManager,
};
use draws::battle_context_label;

/// Complete client-side 5v5 / 10v10 Turn-Based Battle Scene, Command Panel & VFX Event Player.
pub struct BattleClientState {
    pub data: GameData,
    pub catalog: AssetCatalog,
    pub self_unit_ref: UnitRef,
    pub self_class: ClassId,
    pub unlocked_skills: Vec<String>,
    /// Player's allocated 6-point specialization talent ranks (`talent_id -> rank`),
    /// driving live talent-enhanced badges, target counts, and tooltip breakdowns.
    pub talent_ranks: BTreeMap<String, u8>,
    pub snapshot: Option<BattleSnapshot>,
    pub equipped_artifacts: Vec<ArtifactSlotSnapshot>,
    pub pet_roster: Vec<PetSnapshot>,
    pub medicines: Vec<MedicineStack>,
    pub artifact_charge_anims: BTreeMap<u8, (i16, f32)>,
    pub active_tab: CommandTab,
    pub auto_preset: AutoCombatPreset,
    pub turn_countdown_secs: f32,
    pub submitted_turn: Option<u16>,
    pub selected_target: Option<UnitRef>,
    /// Currently commanded friendly unit during the per-unit command wizard (highlighted on 3D arena).
    pub active_command_unit: Option<UnitRef>,
    /// Currently hovered/previewed skill ID driving 3D ground reticles, AOE secondary rings & aiming arc.
    pub hovered_skill_id: Option<String>,
    /// Live narration of the currently animating action during turn playback.
    pub active_playback_banner: String,
    /// MengHuan/ShenWu overhead callout bubble floating above the currently acting unit (`1.15~1.60s`).
    pub active_callout: Option<ActiveCalloutBubble>,
    next_callout_seq: u64,
    /// Active non-blocking Guofeng ink-wash calligraphy Cut-in banner.
    pub active_cutin: Option<ActiveSkillCutin>,
    next_cutin_seq: u64,
    next_float_id: u64,
    recent_hit_combo: HashMap<UnitRef, (u8, f32)>,

    // Unified MengHuan/ShenWu ActionDirector playback engine
    pub director: Option<DirectorState>,
    pub playback_speed: PlaybackSpeedPreset,
    pub acted_units_this_turn: Vec<UnitRef>,
    pub(super) active_dash: Option<(UnitRef, [f32; 3])>,
    pub(super) active_protector_step: Option<(UnitRef, [f32; 3])>,
    pub(super) active_cast_visual: Option<ActiveCastVisualContext>,
    pub(crate) pending_snapshot_after_playback: Option<BattleSnapshot>,
    pub active_vfx: Vec<ActiveBattleVfx>,
    /// Modern 4-stage battle VFX choreographer (`Anticipation -> Travel -> Impact -> Afterglow`).
    pub choreographer: SkillVfxChoreographer,
    /// Real-time Catmull-Rom skeletal weapon-tip ribbon trails rendered by Shader 9 dry-brush ink pass.
    pub weapon_trails: WeaponTrailManager,
    /// Single-draw-call directed velocity-stretched GPU particle pool (`MAX_PARTICLES = 1024`).
    pub particle_pool: DirectedParticlePool,
    /// 120ms diagonal Hit Spark Crosses & 35ms high-speed dash/combo afterimage ghosts.
    pub impact_fx: ImpactSparkAndAfterimageManager,
    /// Active floating 3D tactical artifact manifestations (all 24 artifacts summon their real 3D model aloft!).
    pub active_artifact_manifestations: Vec<ActiveArtifactManifestation>,
    /// Non-blocking battle micro-camera rig (micro-shake, zoom punch, spotlight vignette).
    pub camera_rig: BattleCameraRig,
    /// Peak remaining local hitstop duration across active units (synchronized telemetry).
    pub hitstop_remaining_sec: f32,
    /// Per-unit local hitstop & 45Hz victim impact vibration registry (freezes attacker+victim only).
    pub unit_hitstops: UnitHitstopMap,
    /// Per-unit skeletal loop clock advancing only when the unit is not frozen in local hitstop.
    unit_local_clocks: HashMap<UnitRef, f32>,
    pub(super) active_beat_strike_index: u8,
    pub(super) active_beat_is_multi_hit: bool,
    /// Per-unit incandescent hit-flash & elemental impact tint pulses.
    pub unit_hit_flashes: HashMap<UnitRef, UnitHitFlash>,
    /// Per-unit non-uniform volume-preserving squash-and-stretch spring deformers.
    pub unit_squash: UnitSquashMap,
    sfx_scheduler: DelayedSfxQueue,
    pub floating_texts: Vec<FloatingCombatText>,
    pub unit_overrides: HashMap<UnitRef, UnitAnimOverride>,
    /// Per-unit smooth cross-fade animation state machines updated each `tick(dt)`.
    pub unit_anim_sm: HashMap<UnitRef, UnitAnimStateMachine>,
    /// Units currently holding an active `Defend` / `Protect` stance for this turn.
    pub defending_units: HashSet<UnitRef>,
    battle_clock_sec: f32,
    victory_elapsed_sec: f32,
    pub pending_sfx: Vec<String>,
    pub pending_sfx_cues: Vec<BattleSfxCue>,
    pub combat_log: Vec<String>,
    pub vfx_history: Vec<String>,
    pub sfx_history: Vec<String>,

    // Match telemetry & post-battle settlement
    total_damage_events: usize,
    total_heal_events: usize,
    total_artifacts_cast: usize,
    total_pvp_charges_consumed: usize,
    pub total_medicines_applied: usize,
    pub total_medicine_resisted: usize,
    pub total_pets_summoned: usize,
    pub total_capture_attempts: usize,
    pub total_captures_succeeded: usize,
    pub escrowed_captures: Vec<EscrowedCaptureNotice>,
    pub tactical_stats: MatchTacticalStats,
    pub replay_archive: Option<BattleReplayArchive>,
    pub replay_state: ReplayPlaybackState,
    pub settlement: Option<BattleSettlementView>,
}

impl BattleClientState {
    pub fn new(data: GameData, catalog: AssetCatalog, self_unit_ref: UnitRef, self_class: ClassId) -> Self {
        Self {
            data,
            catalog,
            self_unit_ref,
            self_class,
            unlocked_skills: Vec::new(),
            talent_ranks: BTreeMap::new(),
            snapshot: None,
            equipped_artifacts: Vec::new(),
            pet_roster: Vec::new(),
            medicines: Vec::new(),
            artifact_charge_anims: BTreeMap::new(),
            active_tab: CommandTab::Skills,
            auto_preset: AutoCombatPreset::Manual,
            turn_countdown_secs: 99.0,
            submitted_turn: None,
            selected_target: None,
            active_command_unit: Some(self_unit_ref),
            hovered_skill_id: None,
            active_playback_banner: String::new(),
            active_callout: None,
            next_callout_seq: 1,
            active_cutin: None,
            next_cutin_seq: 1,
            next_float_id: 1,
            recent_hit_combo: HashMap::new(),
            director: None,
            playback_speed: PlaybackSpeedPreset::Classic1x,
            acted_units_this_turn: Vec::new(),
            active_dash: None,
            active_protector_step: None,
            active_cast_visual: None,
            pending_snapshot_after_playback: None,
            active_vfx: Vec::new(),
            choreographer: SkillVfxChoreographer::new(),
            weapon_trails: WeaponTrailManager::default(),
            particle_pool: DirectedParticlePool::new(),
            impact_fx: ImpactSparkAndAfterimageManager::default(),
            active_artifact_manifestations: Vec::new(),
            camera_rig: BattleCameraRig::new(),
            hitstop_remaining_sec: 0.0,
            unit_hitstops: UnitHitstopMap::default(),
            unit_local_clocks: HashMap::new(),
            active_beat_strike_index: 0,
            active_beat_is_multi_hit: false,
            unit_hit_flashes: HashMap::new(),
            unit_squash: UnitSquashMap::default(),
            sfx_scheduler: DelayedSfxQueue::new(),
            floating_texts: Vec::new(),
            unit_overrides: HashMap::new(),
            unit_anim_sm: HashMap::new(),
            defending_units: HashSet::new(),
            battle_clock_sec: 0.0,
            victory_elapsed_sec: 0.0,
            pending_sfx: Vec::new(),
            pending_sfx_cues: Vec::new(),
            combat_log: Vec::new(),
            vfx_history: Vec::new(),
            sfx_history: Vec::new(),
            total_damage_events: 0,
            total_heal_events: 0,
            total_artifacts_cast: 0,
            total_pvp_charges_consumed: 0,
            total_medicines_applied: 0,
            total_medicine_resisted: 0,
            total_pets_summoned: 0,
            total_capture_attempts: 0,
            total_captures_succeeded: 0,
            escrowed_captures: Vec::new(),
            tactical_stats: MatchTacticalStats::default(),
            replay_archive: None,
            replay_state: ReplayPlaybackState::default(),
            settlement: None,
        }
    }

    /// Unified hitstop-aware battle simulation clock (seconds) shared by animations, VFX & shaders.
    pub fn battle_clock_sec(&self) -> f32 {
        self.battle_clock_sec
    }

    /// Sync the player's equipped up-to-10-slot artifact dock, 20-slot carried pet roster, unlocked skills, and 4-category medicines.
    pub fn sync_char_loadout(&mut self, char_snap: &CharSnapshot) {
        self.self_class = char_snap.class_id;
        self.unlocked_skills = char_snap.unlocked_skills.clone();
        self.talent_ranks.clear();
        for t in &char_snap.talents {
            if t.rank > 0 {
                self.talent_ranks.insert(t.talent_id.clone(), t.rank);
            }
        }
        let mut equipped: Vec<ArtifactSlotSnapshot> = char_snap
            .artifacts
            .iter()
            .filter(|a| a.equipped_slot.is_some())
            .cloned()
            .collect();
        equipped.sort_by_key(|a| a.equipped_slot.unwrap_or(99));
        equipped.truncate(self.data.artifacts.max_equipped);
        self.equipped_artifacts = equipped;

        let mut pets: Vec<PetSnapshot> = char_snap
            .pets
            .iter()
            .filter(|p| p.loadout_slot.is_some())
            .cloned()
            .collect();
        pets.sort_by_key(|p| p.loadout_slot.unwrap_or(99));
        pets.truncate(self.data.pets.max_loadout_slots);
        self.pet_roster = pets;

        self.medicines = char_snap.medicines.clone();
    }

    /// Directly set equipped artifacts (handy for guild-war / battle replay previews).
    pub fn set_equipped_artifacts(&mut self, mut arts: Vec<ArtifactSlotSnapshot>) {
        arts.sort_by_key(|a| a.equipped_slot.unwrap_or(99));
        arts.truncate(self.data.artifacts.max_equipped);
        self.equipped_artifacts = arts;
    }

    pub fn is_playing_events(&self) -> bool {
        self.director.as_ref().is_some_and(|d| !d.finished)
    }

    pub fn has_pending_turn_transition(&self) -> bool {
        self.pending_snapshot_after_playback.is_some()
    }

    pub fn set_playback_speed(&mut self, preset: PlaybackSpeedPreset) {
        self.playback_speed = preset;
        if let Some(d) = self.director.take() {
            self.director = Some(with_speed_preset(d, preset));
        }
    }

    /// Inspect live director telemetry: `(acting_unit_ref, active_phase, (cur, total), effective_mult)`.
    pub fn active_playback_telemetry(
        &self,
    ) -> (Option<UnitRef>, Option<ActionPhase>, (usize, usize), f32) {
        let mult = effective_speed_multiplier(self.playback_speed, self.is_pvp_battle());
        let Some(dir) = &self.director else {
            return (None, None, (0, 0), mult);
        };
        let acting = director_active_sequence(dir).and_then(|s| s.sequence.actor);
        let phase = director_active_phase(dir);
        let prog = director_action_progress(dir);
        (acting, phase, prog, mult)
    }

    pub fn is_pvp_battle(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.context.is_pvp())
    }

    pub fn self_unit(&self) -> Option<&BattleUnitSnapshot> {
        self.snapshot
            .as_ref()?
            .units
            .iter()
            .find(|u| u.unit_ref == self.self_unit_ref)
    }

    pub fn unit_snapshot(&self, uref: UnitRef) -> Option<&BattleUnitSnapshot> {
        self.snapshot
            .as_ref()?
            .units
            .iter()
            .find(|u| u.unit_ref == uref)
    }

    pub fn unit_display_name(&self, uref: UnitRef) -> String {
        self.unit_snapshot(uref)
            .or_else(|| {
                self.pending_snapshot_after_playback
                    .as_ref()
                    .and_then(|s| s.units.iter().find(|u| u.unit_ref == uref))
            })
            .map(|u| u.name.clone())
            .unwrap_or_else(|| format!("{:?}#{}", uref.side, uref.slot))
    }

    /// Ordered list of alive friendly units the player commands this turn:
    /// - PVE: Self Hero -> Self Active Pet -> Allied Heroes (slots 1..5) -> Allied Pets (slots 6..10)
    /// - PVP: Self Hero -> Self Active Pet
    pub fn controllable_units(&self) -> Vec<UnitRef> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let is_pvp = snap.context.is_pvp();
        let side = self.self_unit_ref.side;
        let own_pet = UnitRef {
            side,
            slot: self.self_unit_ref.slot + 5,
        };
        let mut order = Vec::new();
        if snap
            .units
            .iter()
            .any(|u| u.unit_ref == self.self_unit_ref && commands::can_unit_queue_action(u))
        {
            order.push(self.self_unit_ref);
        }
        if snap.units.iter().any(|u| u.unit_ref == own_pet && u.alive) {
            order.push(own_pet);
        }
        if !is_pvp {
            let mut other_heroes: Vec<u8> = snap
                .units
                .iter()
                .filter(|u| {
                    u.unit_ref.side == side
                        && !u.is_pet
                        && commands::can_unit_queue_action(u)
                        && u.unit_ref != self.self_unit_ref
                })
                .map(|u| u.unit_ref.slot)
                .collect();
            other_heroes.sort_unstable();
            for slot in other_heroes {
                order.push(UnitRef { side, slot });
                let ally_pet = UnitRef {
                    side,
                    slot: slot + 5,
                };
                if snap.units.iter().any(|u| u.unit_ref == ally_pet && u.alive) {
                    order.push(ally_pet);
                }
            }
        }
        order
    }

    pub fn default_enemy_target(&self) -> Option<UnitRef> {
        let enemy_side = match self.self_unit_ref.side {
            BattleSide::TeamA => BattleSide::TeamB,
            BattleSide::TeamB => BattleSide::TeamA,
        };
        self.snapshot
            .as_ref()?
            .units
            .iter()
            .find(|u| u.unit_ref.side == enemy_side && u.alive)
            .map(|u| u.unit_ref)
    }

    /// Consume authoritative `ServerMsg` battle messages (`BattleStart`, `BattleReconnect`, `TurnResolution`, `BattleEnd`).
    pub fn apply_server_msg(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::BattleStart(snap) | ServerMsg::BattleReconnect(snap) => {
                self.turn_countdown_secs = snap.turn_deadline_secs.max(1) as f32;
                self.submitted_turn = None;
                self.settlement = None;
                self.director = None;
                self.acted_units_this_turn.clear();
                self.active_callout = None;
                self.active_dash = None;
                self.active_protector_step = None;
                self.pending_snapshot_after_playback = None;
                self.active_vfx.clear();
                self.choreographer.clear();
                self.active_artifact_manifestations.clear();
                self.camera_rig.reset();
                self.hitstop_remaining_sec = 0.0;
                self.unit_hitstops.clear();
                self.unit_local_clocks.clear();
                self.active_beat_strike_index = 0;
                self.active_beat_is_multi_hit = false;
                self.weapon_trails.clear();
                self.particle_pool.clear();
                self.impact_fx.clear();
                self.unit_hit_flashes.clear();
                self.unit_squash.clear();
                self.sfx_scheduler.clear();
                self.pending_sfx.clear();
                self.pending_sfx_cues.clear();
                self.floating_texts.clear();
                self.recent_hit_combo.clear();
                self.hovered_skill_id = None;
                self.active_cutin = None;
                self.unit_overrides.clear();
                self.unit_anim_sm.clear();
                self.defending_units.clear();
                self.escrowed_captures.clear();
                self.battle_clock_sec = 0.0;
                self.victory_elapsed_sec = 0.0;
                self.combat_log.push(format!(
                    "=== 战斗开始 #{}（{}，第 {} 回合）===",
                    snap.battle_id,
                    battle_context_label(&snap.context),
                    snap.turn
                ));
                self.active_playback_banner.clear();
                // Trigger 灵虚先觉 passive opening foresight aura on round-1 Lingxu heroes
                if snap.turn == 1 {
                    for u in &snap.units {
                        if u.alive && u.class_id == Some(ClassId::Lingxu) {
                            let (p, _) = formation_world_pos(u.unit_ref.side, u.formation_pos, u.is_pet);
                            self.spawn_vfx("vfx_passive_lingxu", [p[0], 0.35, p[2]], 0.72, 1.12);
                        }
                    }
                }
                self.begin_replay_archive(&snap);
                self.snapshot = Some(snap);
                self.selected_target = self.default_enemy_target();
                self.active_command_unit = self.controllable_units().into_iter().next().or(Some(self.self_unit_ref));
            }
            ServerMsg::TurnResolution {
                battle_id: _,
                turn,
                events,
                snapshot,
            } => {
                self.record_turn_for_replay(turn, &events, &snapshot);
                self.hovered_skill_id = None;
                self.acted_units_this_turn.clear();
                self.active_callout = None;
                self.active_dash = None;
                self.active_protector_step = None;
                let compiled = compile_turn_choreography(&events, &self.data);
                self.director = if compiled.is_empty() {
                    None
                } else {
                    Some(create_director_state(compiled, self.playback_speed))
                };
                self.pending_snapshot_after_playback = Some(snapshot);
            }
            ServerMsg::BattleEnd {
                battle_id,
                winner,
                rewards_summary,
            } => {
                let total_turns = self
                    .pending_snapshot_after_playback
                    .as_ref()
                    .or(self.snapshot.as_ref())
                    .map(|s| s.turn)
                    .unwrap_or(1);
                self.settlement = Some(BattleSettlementView {
                    battle_id,
                    winner,
                    self_won: winner == Some(self.self_unit_ref.side),
                    total_turns,
                    total_damage_events: self.total_damage_events,
                    total_heal_events: self.total_heal_events,
                    total_artifacts_cast: self.total_artifacts_cast,
                    total_pvp_charges_consumed: self.total_pvp_charges_consumed,
                    rewards_summary,
                });
            }
            _ => {}
        }
    }

}
