//! Platform-neutral (Native + WASM) 5v5/10v10 Diagonal Turn-Based Battle Scene,
//! 10-Slot Artifact Dock (with live PVP -1 charge animation & 0-charge disabling),
//! Class Skill Command Panel, and Sequential `BattleEvent` -> `xianforge` VFX/SFX Playback Engine.

use std::collections::{BTreeMap, HashMap, VecDeque};

use game_data::{ClassId, GameData, Grade, MedicineCategory, PetRole};
use shared_proto::{
    ArtifactSlotSnapshot, AutoCombatPreset, BattleContext, BattleEvent, BattleSide, BattleSnapshot,
    BattleUnitSnapshot, CharSnapshot, ClientMsg, MedicineStack, PetSnapshot, ServerMsg,
    StatusEffectView, TurnCommand, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

use crate::catalog::AssetCatalog;
use crate::render_core::{Camera25D, SceneDrawRequest};

/// Compute classic 45° diagonal opposing 5v5 / 10v10 formation coordinates.
///
/// - `slot 0..5`: Heroes arranged along the back diagonal row.
/// - `slot 5..10`: Active summon pets arranged one row forward toward the center arena.
/// - `TeamA` (ally side): bottom-right diagonal, facing north-west (`yaw = -135°`).
/// - `TeamB` (enemy side): top-left diagonal, facing south-east (`yaw = 45°`).
pub fn diagonal_formation_pos(uref: UnitRef) -> ([f32; 3], f32) {
    let is_pet = uref.slot >= 5;
    let lane = (uref.slot % 5) as f32 - 2.0; // -2.0 .. +2.0 centered on slot 2
    let row_offset = if is_pet { 1.45 } else { 2.95 };

    // 45-degree diagonal basis vectors
    let diag_x = lane * 1.15;
    let diag_z = lane * 0.95;

    match uref.side {
        BattleSide::TeamA => {
            // Bottom-right diagonal facing top-left
            let x = row_offset * 0.85 + diag_x * 0.72;
            let z = row_offset * 0.72 - diag_z * 0.72;
            ([x, 0.0, z], -135.0)
        }
        BattleSide::TeamB => {
            // Top-left diagonal facing bottom-right
            let x = -row_offset * 0.85 + diag_x * 0.72;
            let z = -row_offset * 0.72 - diag_z * 0.72;
            ([x, 0.0, z], 45.0)
        }
    }
}

/// Visual icon badge metadata for active combat statuses (封印 / 护盾 / 灼烧 / 重伤 / 混乱 / 物免).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusIconBadge {
    pub key: String,
    pub short_label: String,
    pub remaining_turns: u8,
    pub is_negative: bool,
}

pub fn format_status_badge(st: &StatusEffectView) -> StatusIconBadge {
    let (short_label, is_negative) = match st.key.as_str() {
        "seal_magic" | "seal_magic_and_shred" => ("封法", true),
        "seal_both" => ("双封", true),
        "seal_artifact" => ("封器", true),
        "seal_medicine" => ("封药", true),
        "chaos" => ("混乱", true),
        "burn" => ("灼烧", true),
        "anti_heal" => ("重伤", true),
        "def_down_major" | "pdef_down" | "mdef_down" => ("破防", true),
        "spd_down" => ("减速", true),
        "rest" => ("休息", true),
        "shield" => ("护盾", false),
        "phys_immune" => ("物免", false),
        "magic_dmg_reduce" => ("法减", false),
        "phys_dmg_reduce" => ("物减", false),
        "seal_immune" => ("抗封", false),
        "counter_stance" => ("防反", false),
        "spd_up" => ("提速", false),
        "patk_up" | "matk_up" | "patk_pdef_up" | "matk_mdef_up" => ("增益", false),
        other => (other, false),
    };
    StatusIconBadge {
        key: st.key.clone(),
        short_label: short_label.to_string(),
        remaining_turns: st.remaining_turns,
        is_negative,
    }
}

/// Interactive skill button displayed in the 「门派技能」 command panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillButtonView {
    pub skill_id: String,
    pub name: String,
    pub mp_cost: u32,
    pub vfx_asset_id: String,
    pub description: String,
    pub target_hint: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Interactive artifact slot displayed in the 「法器（最多 10 槽）」 dock.
#[derive(Debug, Clone)]
pub struct ArtifactButtonView {
    pub slot_idx: u8,
    pub artifact_id: String,
    pub name: String,
    pub asset_id: String,
    pub grade: Grade,
    pub rage_cost: u16,
    pub charges: u16,
    pub max_charges: u16,
    pub is_pvp_cost: bool,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    /// Active PVP `-1` charge animation `(delta, remaining_sec)` triggered right after cast.
    pub charge_anim: Option<(i16, f32)>,
}

/// Active floating damage / crit / heal / status / PVP charge-delta popup.
#[derive(Debug, Clone)]
pub struct FloatingCombatText {
    pub world_pos: [f32; 3],
    pub text: String,
    pub kind: FloatingTextKind,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatingTextKind {
    Damage,
    CritDamage,
    MagicCombo,
    Heal,
    Revive,
    Status,
    PvpChargeDelta,
    MedicineResistance,
}

/// Real-time overhead warning badge showing same-turn medicine resistance state on a target unit.
pub fn medicine_resistance_badge(turn_medicines_taken: u8) -> Option<&'static str> {
    match turn_medicines_taken {
        0 | 1 => None,
        2 => Some("⚠ 下药抗性 -25%"),
        3 => Some("⚠ 药抗 -25% (下药 -50%)"),
        4 => Some("🔥 药抗 -50% (下药 -75%)"),
        5 => Some("🔥 药抗 -75% (下药免疫)"),
        _ => Some("🚫 药物免疫 (-100%)"),
    }
}

/// Effective resistance reduction % (`0 / 25 / 50 / 75 / 100`) if one MORE medicine is fed this turn.
pub fn next_medicine_reduction_pct(turn_medicines_taken: u8) -> u8 {
    match turn_medicines_taken.saturating_add(1) {
        1 | 2 => 0,
        3 => 25,
        4 => 50,
        5 => 75,
        _ => 100,
    }
}

/// Interactive button in the 4-category 「战斗药品（单场上限 10 次）」 command panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MedicineButtonView {
    pub medicine_id: String,
    pub name: String,
    pub category: MedicineCategory,
    pub grade: Grade,
    pub count: u32,
    pub next_resistance_pct: u8,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Interactive button in the 5-slot 「召唤/替换灵兽（单场上限 5 次）」 command panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetSummonButtonView {
    pub loadout_slot: u8,
    pub pet_id: u64,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub asset_id: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Active procedural `xianforge` VFX overlay playing on the 2.5D battlefield.
#[derive(Debug, Clone)]
pub struct ActiveBattleVfx {
    pub vfx_asset_id: String,
    pub world_pos: [f32; 3],
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub scale: f32,
}

/// Transient per-unit dash/cast/hit animation pose driven by the event playback queue.
#[derive(Debug, Clone)]
pub struct UnitAnimOverride {
    pub anim_name: String,
    pub world_offset: [f32; 3],
    pub remaining_sec: f32,
}

/// Queued playback step mapped 1:1 from an authoritative `BattleEvent`.
#[derive(Debug, Clone)]
struct PlaybackStep {
    event: BattleEvent,
    duration_sec: f32,
    elapsed_sec: f32,
    started: bool,
}

/// Final post-battle summary screen shown once `BattleEnd` / `BattleFinished` completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleSettlementView {
    pub battle_id: u64,
    pub winner: Option<BattleSide>,
    pub self_won: bool,
    pub total_turns: u16,
    pub total_damage_events: usize,
    pub total_heal_events: usize,
    pub total_artifacts_cast: usize,
    pub total_pvp_charges_consumed: usize,
    pub rewards_summary: Vec<String>,
}

/// Command bar tab selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTab {
    Skills,
    Artifacts,
    Medicines,
    SummonPets,
    QuickActions,
}

/// Complete client-side 5v5 / 10v10 Turn-Based Battle Scene, Command Panel & VFX Event Player.
pub struct BattleClientState {
    pub data: GameData,
    pub catalog: AssetCatalog,
    pub self_unit_ref: UnitRef,
    pub self_class: ClassId,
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

    // Sequential BattleEvent playback engine
    playback_queue: VecDeque<PlaybackStep>,
    pending_snapshot_after_playback: Option<BattleSnapshot>,
    pub active_vfx: Vec<ActiveBattleVfx>,
    pub floating_texts: Vec<FloatingCombatText>,
    pub unit_overrides: HashMap<UnitRef, UnitAnimOverride>,
    pub pending_sfx: Vec<String>,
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
    pub settlement: Option<BattleSettlementView>,
}

impl BattleClientState {
    pub fn new(data: GameData, catalog: AssetCatalog, self_unit_ref: UnitRef, self_class: ClassId) -> Self {
        Self {
            data,
            catalog,
            self_unit_ref,
            self_class,
            snapshot: None,
            equipped_artifacts: Vec::new(),
            pet_roster: Vec::new(),
            medicines: Vec::new(),
            artifact_charge_anims: BTreeMap::new(),
            active_tab: CommandTab::Skills,
            auto_preset: AutoCombatPreset::Manual,
            turn_countdown_secs: 30.0,
            submitted_turn: None,
            selected_target: None,
            playback_queue: VecDeque::new(),
            pending_snapshot_after_playback: None,
            active_vfx: Vec::new(),
            floating_texts: Vec::new(),
            unit_overrides: HashMap::new(),
            pending_sfx: Vec::new(),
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
            settlement: None,
        }
    }

    /// Sync the player's equipped up-to-10-slot artifact dock, 5-slot pet roster, and 4-category medicines.
    pub fn sync_char_loadout(&mut self, char_snap: &CharSnapshot) {
        self.self_class = char_snap.class_id;
        let mut equipped: Vec<ArtifactSlotSnapshot> = char_snap
            .artifacts
            .iter()
            .filter(|a| a.equipped_slot.is_some())
            .cloned()
            .collect();
        equipped.sort_by_key(|a| a.equipped_slot.unwrap_or(99));
        equipped.truncate(self.data.artifacts.max_equipped as usize);
        self.equipped_artifacts = equipped;

        let mut pets: Vec<PetSnapshot> = char_snap
            .pets
            .iter()
            .filter(|p| p.loadout_slot.is_some())
            .cloned()
            .collect();
        pets.sort_by_key(|p| p.loadout_slot.unwrap_or(99));
        pets.truncate(self.data.pets.max_battle_summons as usize);
        self.pet_roster = pets;

        self.medicines = char_snap.medicines.clone();
    }

    /// Directly set equipped artifacts (handy for guild-war / battle replay previews).
    pub fn set_equipped_artifacts(&mut self, mut arts: Vec<ArtifactSlotSnapshot>) {
        arts.sort_by_key(|a| a.equipped_slot.unwrap_or(99));
        arts.truncate(self.data.artifacts.max_equipped as usize);
        self.equipped_artifacts = arts;
    }

    pub fn is_playing_events(&self) -> bool {
        !self.playback_queue.is_empty()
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
                self.playback_queue.clear();
                self.pending_snapshot_after_playback = None;
                self.active_vfx.clear();
                self.floating_texts.clear();
                self.unit_overrides.clear();
                self.combat_log.push(format!(
                    "=== 战斗开始 #{}（{}，第 {} 回合）===",
                    snap.battle_id,
                    battle_context_label(&snap.context),
                    snap.turn
                ));
                self.snapshot = Some(snap);
                self.selected_target = self.default_enemy_target();
            }
            ServerMsg::TurnResolution {
                battle_id: _,
                turn: _,
                events,
                snapshot,
            } => {
                for ev in events {
                    let dur = event_duration_secs(&ev);
                    self.playback_queue.push_back(PlaybackStep {
                        event: ev,
                        duration_sec: dur,
                        elapsed_sec: 0.0,
                        started: false,
                    });
                }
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

    /// Build the 「门派技能」 buttons (all 6 default Rank-1 core skills + any unlocked branch skills).
    pub fn skill_buttons(&self) -> Vec<SkillButtonView> {
        let Some(cls) = self.data.class(self.self_class) else {
            return Vec::new();
        };
        let self_u = self.self_unit();
        let cur_mp = self_u.map(|u| u.mp).unwrap_or(0);
        let alive = self_u.is_some_and(|u| u.alive);
        let sealed_magic = self_u.is_some_and(|u| {
            u.statuses
                .iter()
                .any(|s| matches!(s.key.as_str(), "seal_magic" | "seal_magic_and_shred" | "seal_both" | "chaos"))
        });

        cls.skills
            .iter()
            .filter(|s| s.required_talent.is_none())
            .map(|sk| {
                let (enabled, disabled_reason) = if !alive {
                    (false, Some("已倒地，等待复活".into()))
                } else if sealed_magic {
                    (false, Some("被封印中，无法释放门派技能".into()))
                } else if cur_mp < sk.mp_cost {
                    (false, Some(format!("法力不足（需 {} MP）", sk.mp_cost)))
                } else {
                    (true, None)
                };
                SkillButtonView {
                    skill_id: sk.id.clone(),
                    name: sk.name.clone(),
                    mp_cost: sk.mp_cost,
                    vfx_asset_id: sk.vfx_asset_id.clone(),
                    description: sk.description.clone(),
                    target_hint: format!("{:?}", sk.target),
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Build the 「法器（最多 10 槽）」 dock with live remaining charges, 0-charge disabling, and PVP `-1` animation.
    pub fn artifact_dock_buttons(&self) -> Vec<ArtifactButtonView> {
        let is_pvp = self.is_pvp_battle();
        let self_u = self.self_unit();
        let cur_rage = self_u.map(|u| u.rage).unwrap_or(0);
        let alive = self_u.is_some_and(|u| u.alive);
        let sealed_art = self_u.is_some_and(|u| u.statuses.iter().any(|s| s.key == "seal_artifact"));

        self.equipped_artifacts
            .iter()
            .enumerate()
            .take(10)
            .map(|(i, inst)| {
                let slot_idx = inst.equipped_slot.unwrap_or(i as u8);
                let spec = self.data.artifact(&inst.artifact_id);
                let name = spec.map(|s| s.name.clone()).unwrap_or_else(|| inst.artifact_id.clone());
                let asset_id = spec
                    .map(|s| s.asset_id.clone())
                    .unwrap_or_else(|| "item_qingxu_vase".to_string());
                let rage_cost = spec.map(|s| s.rage_cost).unwrap_or(50);

                let (enabled, disabled_reason) = if !alive {
                    (false, Some("已倒地".into()))
                } else if sealed_art {
                    (false, Some("被【禁器玄篆】封禁法器".into()))
                } else if is_pvp && inst.charges == 0 {
                    (false, Some("充能为 0（请用同名法器充能）".into()))
                } else if cur_rage < rage_cost {
                    (false, Some(format!("战意不足（需 {rage_cost} 战意）")))
                } else {
                    (true, None)
                };

                ArtifactButtonView {
                    slot_idx,
                    artifact_id: inst.artifact_id.clone(),
                    name,
                    asset_id,
                    grade: inst.grade,
                    rage_cost,
                    charges: inst.charges,
                    max_charges: inst.max_charges,
                    is_pvp_cost: is_pvp,
                    enabled,
                    disabled_reason,
                    charge_anim: self.artifact_charge_anims.get(&slot_idx).copied(),
                }
            })
            .collect()
    }

    /// Build the 4-category 「战斗药品」 command panel with live per-target resistance warnings (`0/25/50/75/100%`).
    pub fn medicine_buttons(&self, target: Option<UnitRef>) -> Vec<MedicineButtonView> {
        let self_u = self.self_unit();
        let meds_used = self_u.map(|u| u.medicines_used).unwrap_or(0);
        let max_meds = self.data.medicines.max_per_battle;
        let target_u = target.and_then(|t| {
            self.snapshot
                .as_ref()
                .and_then(|s| s.units.iter().find(|u| u.unit_ref == t))
        });
        let target_turn_meds = target_u.map(|u| u.turn_medicines_taken).unwrap_or(0);
        let target_sealed_med = target_u
            .is_some_and(|u| u.statuses.iter().any(|s| s.key == "seal_medicine"));
        let next_red = next_medicine_reduction_pct(target_turn_meds);

        self.medicines
            .iter()
            .map(|stack| {
                let name = self
                    .data
                    .medicines
                    .medicines
                    .iter()
                    .find(|m| m.id == stack.medicine_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| stack.medicine_id.clone());
                let (enabled, disabled_reason) = if stack.count == 0 {
                    (false, Some("库存不足".into()))
                } else if meds_used >= max_meds {
                    (false, Some(format!("单场已达 {max_meds} 次服药上限")))
                } else if target_sealed_med {
                    (false, Some("目标被封药，无法服药".into()))
                } else {
                    (true, None)
                };
                MedicineButtonView {
                    medicine_id: stack.medicine_id.clone(),
                    name,
                    category: stack.category,
                    grade: stack.grade,
                    count: stack.count,
                    next_resistance_pct: next_red,
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Build the 5-slot 「召唤/替换灵兽」 command panel respecting the strict 5-summon battle cap.
    pub fn pet_summon_buttons(&self) -> Vec<PetSummonButtonView> {
        let self_u = self.self_unit();
        let summons_used = self_u.map(|u| u.summons_used).unwrap_or(0);
        let max_summons = self.data.pets.max_battle_summons;
        let alive = self_u.is_some_and(|u| u.alive);

        self.pet_roster
            .iter()
            .map(|p| {
                let slot = p.loadout_slot.unwrap_or(0);
                let asset_id = self
                    .data
                    .pet(&p.archetype_id)
                    .map(|a| a.asset_id.clone())
                    .unwrap_or_else(|| "pet_yunling".into());
                let (enabled, disabled_reason) = if !alive {
                    (false, Some("角色已倒地，无法召唤".into()))
                } else if summons_used >= max_summons {
                    (false, Some(format!("单场已召满 {max_summons} 只召唤兽")))
                } else {
                    (true, None)
                };
                PetSummonButtonView {
                    loadout_slot: slot,
                    pet_id: p.pet_id,
                    name: p.name.clone(),
                    role: p.role,
                    grade: p.grade,
                    aptitude: p.aptitude,
                    asset_id,
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Validate and build `ClientMsg::SubmitTurnCommand` for the active turn.
    pub fn submit_command(
        &mut self,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<ClientMsg, String> {
        let snap = self
            .snapshot
            .as_ref()
            .ok_or_else(|| "Not currently in battle".to_string())?;
        if self.submitted_turn == Some(snap.turn) {
            return Err(format!("Turn {} command already submitted", snap.turn));
        }
        if let TurnCommand::UseArtifact { artifact_slot, .. } = &char_cmd {
            let dock = self.artifact_dock_buttons();
            let btn = dock
                .iter()
                .find(|b| b.slot_idx == *artifact_slot)
                .ok_or_else(|| format!("Artifact slot {artifact_slot} is empty"))?;
            if !btn.enabled {
                return Err(btn
                    .disabled_reason
                    .clone()
                    .unwrap_or_else(|| "Artifact cannot be cast".into()));
            }
        }
        if matches!(char_cmd, TurnCommand::Retreat) && snap.context.is_pvp() {
            return Err("PVP / 帮战对局不可临阵撤退".into());
        }
        self.submitted_turn = Some(snap.turn);
        Ok(ClientMsg::SubmitTurnCommand {
            battle_id: snap.battle_id,
            turn: snap.turn,
            char_cmd,
            pet_cmd,
        })
    }

    pub fn set_auto_combat(&mut self, preset: AutoCombatPreset) -> ClientMsg {
        self.auto_preset = preset;
        ClientMsg::SetAutoCombat { preset }
    }

    /// Advance turn countdown, sequential `BattleEvent` playback, VFX timelines, floating text,
    /// unit dash/hit animations, and PVP `-1` charge badges by `dt_sec`.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);

        // 1. Turn 30s countdown when waiting for player input
        if self.snapshot.is_some() && self.settlement.is_none() && !self.is_playing_events() {
            self.turn_countdown_secs = (self.turn_countdown_secs - dt).max(0.0);
        }

        // 2. Advance sequential BattleEvent playback queue (never stalls or deadlocks!)
        if let Some(front) = self.playback_queue.front_mut() {
            let need_start = !front.started;
            front.started = true;
            front.elapsed_sec += dt;
            let done = front.elapsed_sec >= front.duration_sec;
            let ev_clone = if need_start {
                Some(front.event.clone())
            } else {
                None
            };
            if let Some(ev) = ev_clone {
                self.dispatch_event_visuals(&ev);
            }
            if done {
                self.playback_queue.pop_front();
                // If queue just finished, commit post-turn authoritative snapshot & reset 30s timer!
                if self.playback_queue.is_empty() {
                    if let Some(next_snap) = self.pending_snapshot_after_playback.take() {
                        self.turn_countdown_secs = next_snap.turn_deadline_secs.max(1) as f32;
                        self.submitted_turn = None;
                        self.snapshot = Some(next_snap);
                        if self.selected_target.is_none() {
                            self.selected_target = self.default_enemy_target();
                        }
                    }
                }
            }
        }

        // 3. Advance active procedural VFX overlays
        for v in &mut self.active_vfx {
            v.elapsed_sec += dt;
        }
        self.active_vfx.retain(|v| v.elapsed_sec < v.duration_sec);

        // 4. Advance floating combat text
        for ft in &mut self.floating_texts {
            ft.elapsed_sec += dt;
            ft.world_pos[1] += dt * 0.65;
        }
        self.floating_texts.retain(|ft| ft.elapsed_sec < ft.duration_sec);

        // 5. Advance unit animation overrides
        self.unit_overrides.retain(|_, ov| {
            ov.remaining_sec -= dt;
            ov.remaining_sec > 0.0
        });

        // 6. Advance PVP artifact `-1` charge animation badges
        self.artifact_charge_anims.retain(|_, (_, rem)| {
            *rem -= dt;
            *rem > 0.0
        });
    }

    fn dispatch_event_visuals(&mut self, ev: &BattleEvent) {
        match ev {
            BattleEvent::TurnStarted { turn } => {
                self.combat_log.push(format!("--- 第 {turn} 回合结算 ---"));
            }
            BattleEvent::SkillCast {
                actor,
                skill_id,
                mp_spent,
            } => {
                let (sname, vfx_id, is_melee) = match self.data.skill(skill_id) {
                    Some(sk) => (
                        sk.name.clone(),
                        sk.vfx_asset_id.clone(),
                        matches!(sk.kind, game_data::SkillKind::PhysicalAttack),
                    ),
                    None => (skill_id.clone(), "vfx_lightning_strike".to_string(), false),
                };
                self.combat_log
                    .push(format!("{actor:?} 释放技能【{sname}】（-{mp_spent} MP）"));
                let (pos, _) = diagonal_formation_pos(*actor);
                let dash = if is_melee {
                    match actor.side {
                        BattleSide::TeamA => [-0.75, 0.0, -0.55],
                        BattleSide::TeamB => [0.75, 0.0, 0.55],
                    }
                } else {
                    [0.0, 0.0, 0.0]
                };
                self.unit_overrides.insert(
                    *actor,
                    UnitAnimOverride {
                        anim_name: if is_melee { "attack" } else { "cast" }.into(),
                        world_offset: dash,
                        remaining_sec: 0.42,
                    },
                );
                self.spawn_vfx(&vfx_id, [pos[0], 0.35, pos[2]], 0.55, 1.15);
                self.push_sfx(vfx_to_sfx(&vfx_id));
            }
            BattleEvent::ArtifactCast {
                actor,
                artifact_id,
                rage_spent,
                pvp_charge_consumed,
                remaining_charges,
            } => {
                self.total_artifacts_cast += 1;
                let aname = self
                    .data
                    .artifact(artifact_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| artifact_id.clone());
                let (pos, _) = diagonal_formation_pos(*actor);
                self.unit_overrides.insert(
                    *actor,
                    UnitAnimOverride {
                        anim_name: "cast".into(),
                        world_offset: [0.0, 0.0, 0.0],
                        remaining_sec: 0.45,
                    },
                );
                let vfx = artifact_to_vfx(artifact_id);
                self.spawn_vfx(vfx, [pos[0], 0.45, pos[2]], 0.65, 1.28);
                self.push_sfx("sfx_artifact_cast");

                if *pvp_charge_consumed {
                    self.total_pvp_charges_consumed += 1;
                    self.floating_texts.push(FloatingCombatText {
                        world_pos: [pos[0], 2.05, pos[2]],
                        text: format!("【{aname}】PVP充能 -1 (余{remaining_charges})"),
                        kind: FloatingTextKind::PvpChargeDelta,
                        elapsed_sec: 0.0,
                        duration_sec: 1.1,
                    });
                    // Sync live 10-slot artifact dock count + trigger `-1` badge animation for self!
                    if *actor == self.self_unit_ref {
                        for (idx, slot) in self.equipped_artifacts.iter_mut().enumerate() {
                            if slot.artifact_id == *artifact_id {
                                slot.charges = *remaining_charges;
                                let slot_idx = slot.equipped_slot.unwrap_or(idx as u8);
                                self.artifact_charge_anims.insert(slot_idx, (-1, 1.0));
                                break;
                            }
                        }
                    }
                }
                self.combat_log.push(format!(
                    "{actor:?} 祭出法器【{aname}】（-{rage_spent} 战意，PVP扣充能={pvp_charge_consumed}，余 {remaining_charges}）"
                ));
            }
            BattleEvent::DamageDealt {
                actor: _,
                target,
                amount,
                shield_absorbed,
                is_crit,
                is_magic_combo,
                protected_by: _,
            } => {
                self.total_damage_events += 1;
                let (pos, _) = diagonal_formation_pos(*target);
                self.unit_overrides.insert(
                    *target,
                    UnitAnimOverride {
                        anim_name: "hit".into(),
                        world_offset: [0.0, 0.0, 0.0],
                        remaining_sec: 0.30,
                    },
                );
                let (text, kind) = if *is_crit {
                    self.push_sfx("sfx_crit_burst");
                    (format!("暴击 -{amount}!"), FloatingTextKind::CritDamage)
                } else if *is_magic_combo {
                    self.push_sfx("sfx_hit_impact");
                    (format!("法连 -{amount}"), FloatingTextKind::MagicCombo)
                } else {
                    self.push_sfx("sfx_hit_impact");
                    (format!("-{amount}"), FloatingTextKind::Damage)
                };
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.55, pos[2]],
                    text,
                    kind,
                    elapsed_sec: 0.0,
                    duration_sec: 0.9,
                });
                if *shield_absorbed > 0 {
                    self.spawn_vfx("vfx_buff_shield", [pos[0], 0.4, pos[2]], 0.45, 1.0);
                }
            }
            BattleEvent::Healed {
                actor: _,
                target,
                amount,
            } => {
                self.total_heal_events += 1;
                let (pos, _) = diagonal_formation_pos(*target);
                self.spawn_vfx("vfx_heal_aura", [pos[0], 0.3, pos[2]], 0.55, 1.05);
                self.push_sfx("sfx_heal_aura");
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.60, pos[2]],
                    text: format!("+{amount}"),
                    kind: FloatingTextKind::Heal,
                    elapsed_sec: 0.0,
                    duration_sec: 0.9,
                });
            }
            BattleEvent::Revived {
                actor: _,
                target,
                hp_restored,
            } => {
                let (pos, _) = diagonal_formation_pos(*target);
                self.spawn_vfx("vfx_revive_lotus", [pos[0], 0.3, pos[2]], 0.70, 1.25);
                self.push_sfx("sfx_revive_dew");
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.75, pos[2]],
                    text: format!("复生 +{hp_restored}"),
                    kind: FloatingTextKind::Revive,
                    elapsed_sec: 0.0,
                    duration_sec: 1.0,
                });
            }
            BattleEvent::StatusApplied {
                actor: _,
                target,
                status_key,
                turns: _,
                resisted,
            } => {
                let (pos, _) = diagonal_formation_pos(*target);
                if !*resisted {
                    let vfx = status_to_vfx(status_key);
                    self.spawn_vfx(vfx, [pos[0], 0.35, pos[2]], 0.50, 1.0);
                    self.push_sfx(vfx_to_sfx(vfx));
                }
                let txt = if *resisted {
                    "抵抗!".to_string()
                } else {
                    format_status_badge(&StatusEffectView {
                        key: status_key.clone(),
                        remaining_turns: 1,
                        value: 0,
                    })
                    .short_label
                };
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.85, pos[2]],
                    text: txt,
                    kind: FloatingTextKind::Status,
                    elapsed_sec: 0.0,
                    duration_sec: 0.85,
                });
            }
            BattleEvent::UnitDefeated { unit } => {
                self.unit_overrides.insert(
                    *unit,
                    UnitAnimOverride {
                        anim_name: "dead".into(),
                        world_offset: [0.0, 0.0, 0.0],
                        remaining_sec: 1.5,
                    },
                );
                self.combat_log.push(format!("{unit:?} 倒地退场"));
            }
            BattleEvent::MedicineApplied {
                actor,
                target,
                medicine_id,
                category,
                battle_count,
                turn_count,
                reduction_pct,
                effective_value,
                succeeded,
            } => {
                self.total_medicines_applied += 1;
                let (pos, _) = diagonal_formation_pos(*target);
                self.spawn_vfx("vfx_heal_aura", [pos[0], 0.35, pos[2]], 0.55, 1.05);
                self.push_sfx("sfx_heal_aura");
                let mname = self
                    .data
                    .medicines
                    .medicines
                    .iter()
                    .find(|m| m.id == *medicine_id)
                    .map(|m| m.name.as_str())
                    .unwrap_or(medicine_id.as_str());
                let (text, kind) = if *reduction_pct > 0 {
                    (
                        format!(
                            "药抗 -{reduction_pct}%! {mname} {}",
                            if *effective_value > 0 {
                                format!("+{effective_value}")
                            } else if *succeeded {
                                "生效".into()
                            } else {
                                "衰减".into()
                            }
                        ),
                        FloatingTextKind::MedicineResistance,
                    )
                } else {
                    let eff = match category {
                        MedicineCategory::HealHp => format!("回血 +{effective_value}"),
                        MedicineCategory::RestoreMp => format!("回蓝 +{effective_value}"),
                        MedicineCategory::CleanseSeal => "解封成功".into(),
                        MedicineCategory::CleanseDebuff => "净化异常".into(),
                    };
                    (format!("{mname} {eff}"), FloatingTextKind::Heal)
                };
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.95, pos[2]],
                    text,
                    kind,
                    elapsed_sec: 0.0,
                    duration_sec: 1.05,
                });
                if *actor == self.self_unit_ref {
                    if let Some(st) = self
                        .medicines
                        .iter_mut()
                        .find(|m| m.medicine_id == *medicine_id)
                    {
                        st.count = st.count.saturating_sub(1);
                    }
                }
                self.combat_log.push(format!(
                    "{actor:?} 对 {target:?} 服用【{mname}】（本场 {battle_count}/10，本回合第 {turn_count} 药，抗性 -{reduction_pct}%，生效 {effective_value}）"
                ));
            }
            BattleEvent::MedicineResisted {
                actor,
                target,
                medicine_id,
                turn_count,
                reduction_pct,
                fully_negated,
            } => {
                self.total_medicine_resisted += 1;
                let (pos, _) = diagonal_formation_pos(*target);
                let text = if *fully_negated {
                    format!("药物免疫 (-100%)! 本回合第 {turn_count} 药无效")
                } else {
                    format!("药抗 -{reduction_pct}%! 本回合第 {turn_count} 药触发抗性")
                };
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 2.10, pos[2]],
                    text: text.clone(),
                    kind: FloatingTextKind::MedicineResistance,
                    elapsed_sec: 0.0,
                    duration_sec: 1.15,
                });
                self.combat_log.push(format!(
                    "{actor:?} -> {target:?} [{medicine_id}] {text}"
                ));
            }
            BattleEvent::PetSummoned {
                owner,
                pet_unit,
                pet_name,
                summons_used,
            } => {
                self.total_pets_summoned += 1;
                let (pos, _) = diagonal_formation_pos(*pet_unit);
                self.spawn_vfx("vfx_revive_lotus", [pos[0], 0.30, pos[2]], 0.65, 1.20);
                self.push_sfx("sfx_revive_dew");
                self.floating_texts.push(FloatingCombatText {
                    world_pos: [pos[0], 1.85, pos[2]],
                    text: format!("召唤【{pet_name}】({summons_used}/5)"),
                    kind: FloatingTextKind::Revive,
                    elapsed_sec: 0.0,
                    duration_sec: 1.0,
                });
                self.combat_log.push(format!(
                    "{owner:?} 召唤灵兽【{pet_name}】登阵 {pet_unit:?}（已召 {summons_used}/5）"
                ));
            }
            BattleEvent::BattleFinished {
                winner,
                total_turns,
            } => {
                if self.settlement.is_none() {
                    self.settlement = Some(BattleSettlementView {
                        battle_id: self.snapshot.as_ref().map(|s| s.battle_id).unwrap_or(0),
                        winner: *winner,
                        self_won: *winner == Some(self.self_unit_ref.side),
                        total_turns: *total_turns,
                        total_damage_events: self.total_damage_events,
                        total_heal_events: self.total_heal_events,
                        total_artifacts_cast: self.total_artifacts_cast,
                        total_pvp_charges_consumed: self.total_pvp_charges_consumed,
                        rewards_summary: Vec::new(),
                    });
                }
                self.combat_log
                    .push(format!("=== 战斗结束（胜方：{winner:?}，共 {total_turns} 回合）==="));
            }
            _ => {}
        }
    }

    fn spawn_vfx(&mut self, vfx_asset_id: &str, world_pos: [f32; 3], duration_sec: f32, scale: f32) {
        if self.catalog.has_visual(vfx_asset_id) {
            self.vfx_history.push(vfx_asset_id.to_string());
            self.active_vfx.push(ActiveBattleVfx {
                vfx_asset_id: vfx_asset_id.to_string(),
                world_pos,
                elapsed_sec: 0.0,
                duration_sec,
                scale,
            });
        }
    }

    fn push_sfx(&mut self, sfx_id: &str) {
        if self.catalog.has_audio(sfx_id) {
            self.pending_sfx.push(sfx_id.to_string());
            self.sfx_history.push(sfx_id.to_string());
        }
    }

    /// Drain newly triggered SFX IDs to pass into `ProceduralAudioEngine` / Web Worker.
    pub fn drain_pending_sfx(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_sfx)
    }

    /// Build 2.5D GPU draw requests for the diagonal 5v5 / 10v10 battlefield + live procedural VFX!
    pub fn build_25d_battle_draws(&self, time_sec: f32) -> (Camera25D, Vec<SceneDrawRequest>) {
        let mut draws = Vec::new();

        // Arena backdrop landmark
        let mut banner = SceneDrawRequest::new("scene_guild_banner", [0.0, 0.0, -4.4]);
        banner.scale = 1.45;
        banner.grade_highlight = Some(Grade::S);
        draws.push(banner);

        if let Some(snap) = &self.snapshot {
            for u in &snap.units {
                let (mut pos, yaw) = diagonal_formation_pos(u.unit_ref);
                let mut anim = if u.alive { "idle".to_string() } else { "dead".to_string() };
                if let Some(ov) = self.unit_overrides.get(&u.unit_ref) {
                    pos[0] += ov.world_offset[0];
                    pos[1] += ov.world_offset[1];
                    pos[2] += ov.world_offset[2];
                    anim = ov.anim_name.clone();
                }
                let asset = if self.catalog.has_visual(&u.asset_id) {
                    u.asset_id.clone()
                } else {
                    "hero_jianxiake".to_string()
                };
                let mut req = SceneDrawRequest::new(asset, pos);
                req.yaw_deg = yaw;
                req.scale = if u.is_pet { 0.86 } else { 1.04 };
                req.anim_name = Some(anim);
                req.time_sec = time_sec;
                req.potential_ignited = u.alive && u.rage >= 100;
                if Some(u.unit_ref) == self.selected_target {
                    req.grade_highlight = Some(Grade::S);
                } else if u.unit_ref == self.self_unit_ref {
                    req.grade_highlight = Some(Grade::A);
                }
                draws.push(req);
            }
        }

        // Overlay active procedural `xianforge` battle VFX
        for vfx in &self.active_vfx {
            let mut req = SceneDrawRequest::new(&vfx.vfx_asset_id, vfx.world_pos);
            req.anim_name = Some("play".into());
            req.time_sec = vfx.elapsed_sec;
            req.scale = vfx.scale;
            req.cast_shadow = false;
            draws.push(req);
        }

        let cam = Camera25D {
            target: Vec3::new(0.0, 0.85, 0.0),
            half_height: 4.3,
            yaw_deg: 0.0,
            pitch_deg: 25.0,
            distance: 22.0,
            outline_px: 1.25,
        };
        (cam, draws)
    }
}

fn battle_context_label(ctx: &BattleContext) -> String {
    match ctx {
        BattleContext::PvpWild { map_id } => format!("野外 PVP · {map_id}"),
        BattleContext::GuildWar { war_epoch, map_id } => {
            format!("第 {war_epoch} 期帮派领地战 · {map_id}")
        }
        BattleContext::PveActivity { activity_id, stage } => {
            format!("PVE 玩法 · {activity_id} 第 {stage} 关")
        }
    }
}

fn event_duration_secs(ev: &BattleEvent) -> f32 {
    match ev {
        BattleEvent::SkillCast { .. } => 0.32,
        BattleEvent::ArtifactCast { .. } => 0.38,
        BattleEvent::DamageDealt { .. } => 0.22,
        BattleEvent::Healed { .. } | BattleEvent::Revived { .. } => 0.26,
        BattleEvent::StatusApplied { .. } => 0.20,
        BattleEvent::UnitDefeated { .. } => 0.24,
        BattleEvent::TurnStarted { .. }
        | BattleEvent::TurnEnded { .. }
        | BattleEvent::BattleFinished { .. } => 0.12,
        _ => 0.08,
    }
}

fn artifact_to_vfx(artifact_id: &str) -> &'static str {
    match artifact_id {
        "art_taiqing_vase" | "art_suxue_cup" | "art_ganlin_chalice" | "art_qingdi_lotus"
        | "art_hanyu_pendant" | "art_songfeng_fan" => "vfx_heal_aura",
        "art_guixu_gourd" | "art_fanhun_talisman" => "vfx_revive_lotus",
        "art_liangyi_mirror" | "art_xuanhuang_bell" | "art_xuanjia_shield"
        | "art_zhoutian_banner" => "vfx_buff_shield",
        "art_pojun_sword" | "art_guanri_cone" | "art_suiyue_hammer" => "vfx_triple_slash",
        "art_lihuo_lamp" | "art_chixiao_banner" => "vfx_fire_lotus",
        "art_suohun_bell" | "art_jinglei_drum" => "vfx_seal_talisman",
        _ => "vfx_buff_atk_def",
    }
}

fn status_to_vfx(status_key: &str) -> &'static str {
    match status_key {
        "seal_magic" | "seal_magic_and_shred" | "seal_artifact" | "seal_medicine" => {
            "vfx_seal_talisman"
        }
        "seal_both" => "vfx_ice_freeze",
        "chaos" => "vfx_soul_maze",
        "burn" => "vfx_buff_burn",
        "anti_heal" | "def_down_major" | "pdef_down" | "mdef_down" => "vfx_buff_antiheal",
        "shield" | "phys_immune" | "magic_dmg_reduce" | "phys_dmg_reduce" | "counter_stance" => {
            "vfx_buff_shield"
        }
        _ => "vfx_buff_atk_def",
    }
}

fn vfx_to_sfx(vfx_id: &str) -> &'static str {
    match vfx_id {
        "vfx_fire_lotus" | "vfx_buff_burn" => "sfx_fire_lotus",
        "vfx_sword_rain" => "sfx_sword_rain",
        "vfx_triple_slash" => "sfx_sword_slash",
        "vfx_heal_aura" => "sfx_heal_aura",
        "vfx_revive_lotus" => "sfx_revive_dew",
        "vfx_seal_talisman" | "vfx_soul_maze" | "vfx_ice_freeze" => "sfx_seal_talisman",
        "vfx_lightning_strike" => "sfx_thunder_strike",
        "vfx_buff_shield" | "vfx_buff_atk_def" => "sfx_buff_shield",
        _ => "sfx_hit_impact",
    }
}
