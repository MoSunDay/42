//! Interactive turn-based PVE encounter launcher driven uniformly by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_core::{
    assemble_tiered_npc_unit, build_solo_matched_helpers, BattleEngine, BattleInitState,
    BattleUnitInit,
};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, ChallengeTierServerEvent, GameErrorCode, ServerMsg,
    TalentAllocation, UnitRef,
};
use xiantier::{
    build_tier_preview_card, compute_reward_scale, error_code, recommend_star_for_char,
    resolve_and_validate_star, score_character_loadout, BPS_SCALE,
};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::party::{PartyCombatantSpec, PartyManager};
use crate::world::WorldManager;

use super::rewards::build_hero_unit_init;
use super::pve_mechanics::{assemble_interactive_pve_encounter, InteractivePveOpts};
use super::{ActiveBattle, PvpBattleManager};

impl PvpBattleManager {
    /// Launch a real-time interactive turn-based PVE battle (solo compatibility wrapper).
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        encounter: &str,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let empty = PartyManager::new();
        self.start_interactive_pve_with_party(db, data, world, sessions, &empty, char_id, encounter, today)
    }

    /// Launch a real-time interactive turn-based PVE battle carrying all `Following` party members
    /// (legacy compatibility wrapper defaulting star tier cleanly via `xiantier`).
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve_with_party(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &PartyManager,
        char_id: u64,
        encounter: &str,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let (snap, _) = self.start_interactive_pve_with_star(
            db, data, world, sessions, parties, char_id, encounter, None, today,
        )?;
        Ok(snap)
    }

    /// Launch a real-time interactive turn-based PVE battle explicitly parameterized by `ChallengeStar`,
    /// returning both the initial `BattleSnapshot` and its `BattleTierAssigned` HUD event.
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve_with_star(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &PartyManager,
        char_id: u64,
        encounter: &str,
        requested_star: Option<ChallengeStar>,
        today: i64,
    ) -> Result<(BattleSnapshot, ChallengeTierServerEvent), GameErrorCode> {
        let is_convoy = encounter == "spirit_convoy";
        self.start_interactive_pve_with_opts(
            db,
            data,
            world,
            sessions,
            parties,
            char_id,
            encounter,
            requested_star,
            InteractivePveOpts {
                is_convoy_ambush: is_convoy,
                ..InteractivePveOpts::default()
            },
            today,
        )
    }

    /// Launch a real-time interactive PVE battle with full daily-mode context (stage/floor, Taixu
    /// fog blessings, or 灵舟护航 ambush flag), wiring each daily mode's unique rules & AI driver.
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve_with_opts(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &PartyManager,
        char_id: u64,
        encounter: &str,
        requested_star: Option<ChallengeStar>,
        opts: InteractivePveOpts<'_>,
        today: i64,
    ) -> Result<(BattleSnapshot, ChallengeTierServerEvent), GameErrorCode> {
        if parties.is_active_follower(char_id) {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let team_a_specs: Vec<PartyCombatantSpec> = parties
            .following_combatants_for(char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec::human(char_id, FormationPos::default_for_slot(0), PartyEffectKind::Balanced)]
            });
        for spec in &team_a_specs {
            if let Some((_, ent)) = world.get_entity(spec.char_id) {
                if ent.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
            }
        }

        let is_convoy_ambush = opts.is_convoy_ambush || encounter == "spirit_convoy";
        let kind = DialogueChallengeKind::from_encounter_key(encounter)
            .unwrap_or(DialogueChallengeKind::DaoSparring);
        let encounter_key = if is_convoy_ambush {
            "spirit_convoy"
        } else {
            canonical_encounter_key(kind)
        };

        let mut artifact_db_ids = HashMap::new();
        let mut participants = HashMap::new();
        let mut units = Vec::new();
        let mut lead_snap = None;

        let mut npc_companion_ids = Vec::new();
        for (slot, spec) in team_a_specs.iter().enumerate() {
            if spec.npc_id.is_some() {
                continue;
            }
            let snap_char = AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)
                .map_err(|e| e.error_code())?;
            if lead_snap.is_none() {
                lead_snap = Some(snap_char.clone());
            }
            let uref = UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            };
            let hero_u = build_hero_unit_init(data, uref, &snap_char, &mut artifact_db_ids)
                .with_formation(spec.formation_pos, spec.effect);
            units.push(hero_u);
            participants.insert(spec.char_id, uref);
        }
        let lead_char = lead_snap.as_ref().ok_or(GameErrorCode::CharacterNotFound)?;
        let leader_aligned_star = xianbond::align_npc_rating_to_player(data, lead_char).star;

        for (slot, spec) in team_a_specs.iter().enumerate() {
            if let Some(npc_id) = spec.npc_id.as_deref() {
                if let Some(npc_spec) = data.npc(npc_id) {
                    let uref = UnitRef {
                        side: BattleSide::TeamA,
                        slot: slot as u8,
                    };
                    let npc_u = game_core::assemble_humanized_npc_unit(
                        data,
                        npc_spec,
                        uref,
                        leader_aligned_star,
                        Some(spec.formation_pos),
                        spec.effect,
                    )
                    .map_err(|e| e.error_code())?;
                    units.push(npc_u);
                    npc_companion_ids.push(npc_spec.id.clone());
                }
            }
        }
        let human_count = team_a_specs.len();

        let resolved_star = match requested_star {
            Some(s) => resolve_and_validate_star(data, kind, Some(s)).map_err(|e| error_code(&e))?,
            None => {
                let rec = recommend_star_for_char(lead_char);
                resolve_and_validate_star(data, kind, Some(rec))
                    .or_else(|_| resolve_and_validate_star(data, kind, None))
                    .map_err(|e| error_code(&e))?
            }
        };

        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let seed = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ char_id.wrapping_mul(0xBF58_476D)
            ^ (now_unix_ms() as u64);

        // Solo play: inject 4 random peer-level petless helpers (or 3 + Escort Core for 灵舟护航!).
        let ally_star = resolved_star.max(ChallengeStar::Star2Wu);
        append_friendly_companions(data, kind, lead_char, human_count, ally_star, seed, &mut units)?;
        if is_convoy_ambush && units.len() >= 5 {
            // Reserve slot 4 on TeamA for the `聚灵宝舟·核心` escort unit!
            units.retain(|u| !(u.unit_ref.side == BattleSide::TeamA && u.unit_ref.slot == 4));
        }

        let occupied_a: Vec<u8> = units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet)
            .map(|u| u.unit_ref.slot)
            .collect();
        let assembly = assemble_interactive_pve_encounter(
            data,
            kind,
            resolved_star,
            human_count,
            Some(lead_char.class_id),
            &occupied_a,
            InteractivePveOpts {
                is_convoy_ambush,
                ..opts
            },
            seed,
        )?;
        units.extend(assembly.extra_team_a_units);
        units.extend(assembly.team_b_units);

        let init = BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: encounter_key.to_string(),
                stage: assembly.stage_number,
            },
            seed,
            units,
        )
        .with_encounter_rules(assembly.rules)
        .with_encounter_summary(assembly.summary);
        let engine = BattleEngine::new(init, data).map_err(|e| e.error_code())?;
        let snap = engine.snapshot();

        self.battles.lock().unwrap().insert(
            battle_id,
            ActiveBattle {
                engine,
                participants,
                submitted_this_turn: HashSet::new(),
                artifact_db_ids,
                pve_encounter: Some(encounter_key.to_string()),
                challenge_kind: Some(kind),
                challenge_star: Some(resolved_star),
                quota_day: Some(today),
                side_marks: HashMap::new(),
                side_deputies: HashMap::new(),
                pet_realm_telemetry: game_ai::PetRealmCaptureTelemetry::new(),
                pve_driver: Some(assembly.driver),
                npc_companion_ids,
                npc_pk_duel: None,
            },
        );

        let tier_event = build_battle_tier_assigned_event(
            data,
            battle_id,
            kind,
            resolved_star,
            score_character_loadout(&lead_char.equipment, &lead_char.pets),
        )?;

        for spec in &team_a_specs {
            if spec.npc_id.is_some() { continue; }
            world.update_entity_flags(spec.char_id, None, Some(true), None);
            sessions.set_active_battle_by_char(spec.char_id, Some(snap.clone()));
            if spec.char_id != char_id {
                world.send_to_char(spec.char_id, ServerMsg::BattleStart(snap.clone()));
                world.send_to_char(
                    spec.char_id,
                    ServerMsg::ChallengeTier(tier_event.clone()),
                );
            }
        }
        Ok((snap, tier_event))
    }
}

/// Build the `BattleTierAssigned` HUD badge event directly from `crates/xiantier`.
pub fn build_battle_tier_assigned_event(
    data: &GameData,
    battle_id: u64,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    loadout: xiantier::CharLoadoutScore,
) -> Result<ChallengeTierServerEvent, GameErrorCode> {
    let card = build_tier_preview_card(data, star, loadout).map_err(|e| error_code(&e))?;
    let scale = compute_reward_scale(data, kind, star).map_err(|e| error_code(&e))?;
    Ok(ChallengeTierServerEvent::BattleTierAssigned {
        battle_id,
        kind,
        star,
        tiangan_label: card.tiangan_badge,
        equip_summary: card.equip_summary,
        gem_level: card.gem_level,
        burn_active: card.burn_active,
        pet_summary: card.pet_summary,
        silver_mult_bps: scale.silver_mult_bps,
        material_qty_mult_bps: scale.material_qty_mult_bps,
        extra_roll_summary: card.extra_roll_summary,
    })
}

fn canonical_encounter_key(kind: DialogueChallengeKind) -> &'static str {
    match kind {
        DialogueChallengeKind::StarMansion => "star_mansion",
        DialogueChallengeKind::HexagramTrial => "hexagram_boss",
        DialogueChallengeKind::FivePeaksPurge => "five_peaks_purge",
        DialogueChallengeKind::TaixuLabyrinth => "taixu_labyrinth",
        DialogueChallengeKind::NineHeavensTower => "tower_trial",
        DialogueChallengeKind::DaoSparring => "dao_sparring",
        DialogueChallengeKind::PetRealmHourlyBoss => "pet_realm_hourly_boss",
    }
}

fn append_friendly_companions(
    data: &GameData,
    kind: DialogueChallengeKind,
    lead_char: &shared_proto::CharSnapshot,
    human_count: usize,
    ally_star: ChallengeStar,
    seed: u64,
    units: &mut Vec<BattleUnitInit>,
) -> Result<(), GameErrorCode> {
    if human_count == 1 {
        let helpers = build_solo_matched_helpers(data, lead_char, lead_char.stats, seed)
            .map_err(|e| e.error_code())?;
        units.extend(helpers);
        return Ok(());
    }
    let needs_third_ally = !matches!(kind, DialogueChallengeKind::DaoSparring);
    if needs_third_ally && human_count == 2 {
        let mage = assemble_tiered_npc_unit(
            data,
            UnitRef { side: BattleSide::TeamA, slot: 2 },
            "仙盟剑首·玄雷",
            ClassId::Xuanlei,
            &[TalentAllocation { talent_id: "xl_aoe_focus".into(), rank: 3 }],
            &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup"],
            &[(40_002, "pet_jiuwei_fox")],
            ally_star,
            BPS_SCALE,
            seed ^ 0xA11E_0002,
        )
        .map_err(|e| e.error_code())?;
        units.push(mage);
    }
    Ok(())
}
