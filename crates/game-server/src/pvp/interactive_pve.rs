//! Interactive turn-based PVE encounter launcher driven uniformly by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_ai::{
    build_dao_sparring_squad_with_star, build_five_peaks_encounter_with_star,
    build_hexagram_sovereign_squad_with_star, build_star_mansion_squad_with_star,
    build_taixu_encounter_with_star, build_tower_guardian_encounter_with_star,
    HexagramEncounterKind, StarMansionFormation,
};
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
        if parties.is_active_follower(char_id) {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let team_a_specs: Vec<PartyCombatantSpec> = parties
            .following_combatants_for(char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec {
                    char_id,
                    formation_pos: FormationPos::default_for_slot(0),
                    effect: PartyEffectKind::Balanced,
                }]
            });
        for spec in &team_a_specs {
            if let Some((_, ent)) = world.get_entity(spec.char_id) {
                if ent.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
            }
        }

        let kind = DialogueChallengeKind::from_encounter_key(encounter)
            .unwrap_or(DialogueChallengeKind::DaoSparring);
        let encounter_key = canonical_encounter_key(kind);

        let mut artifact_db_ids = HashMap::new();
        let mut participants = HashMap::new();
        let mut units = Vec::new();
        let mut lead_snap = None;

        for (slot, spec) in team_a_specs.iter().enumerate() {
            let snap_char = AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)
                .map_err(|e| e.error_code())?;
            if slot == 0 {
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
        let human_count = team_a_specs.len();
        let lead_char = lead_snap.as_ref().ok_or(GameErrorCode::CharacterNotFound)?;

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

        // Solo play: inject 4 random peer-level petless helpers forming 1 Healer + 1 Sealer + 3 DPS!
        // 2-human party play preserves optional 3rd companion for non-DaoSparring modes.
        let ally_star = resolved_star.max(ChallengeStar::Star2Wu);
        append_friendly_companions(data, kind, lead_char, human_count, ally_star, seed, &mut units)?;

        // Authoritative XianTier TeamB enemy squad
        let enemy_units = build_interactive_enemy_squad(data, kind, resolved_star, human_count, seed)?;
        units.extend(enemy_units);

        let init = BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: encounter_key.to_string(),
                stage: 1,
            },
            seed,
            units,
        );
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

fn build_interactive_enemy_squad(
    data: &GameData,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    human_count: usize,
    seed: u64,
) -> Result<Vec<BattleUnitInit>, GameErrorCode> {
    let squad = match kind {
        DialogueChallengeKind::StarMansion => {
            let forms = [
                StarMansionFormation::AzureDragonControl,
                StarMansionFormation::WhiteTigerBurst,
                StarMansionFormation::VermilionBirdMagic,
                StarMansionFormation::BlackTortoiseCounter,
            ];
            let form = forms[(seed as usize) % forms.len()];
            build_star_mansion_squad_with_star(data, form, star, BattleSide::TeamB, seed)
        }
        DialogueChallengeKind::HexagramTrial => {
            let kinds = [
                HexagramEncounterKind::QianHeaven,
                HexagramEncounterKind::KunEarth,
                HexagramEncounterKind::JiJiHarmony,
                HexagramEncounterKind::DaYouBlaze,
            ];
            let hk = kinds[(seed as usize) % kinds.len()];
            build_hexagram_sovereign_squad_with_star(data, hk, star, BattleSide::TeamB, seed)
        }
        DialogueChallengeKind::FivePeaksPurge => {
            build_five_peaks_encounter_with_star(data, 1, star, BattleSide::TeamB, seed).0
        }
        DialogueChallengeKind::TaixuLabyrinth => {
            build_taixu_encounter_with_star(data, true, star, BattleSide::TeamB, seed)
        }
        DialogueChallengeKind::NineHeavensTower => {
            build_tower_guardian_encounter_with_star(data, 1, star, BattleSide::TeamB, seed).0
        }
        DialogueChallengeKind::DaoSparring => {
            if human_count >= 3 {
                build_dao_sparring_squad_with_star(data, star, BattleSide::TeamB, seed)
            } else {
                // Crisp 2-hero sparring scaled strictly by `star` via xiantier.
                // At 1★ 戊- novice sparring, apply a 6,500 bps training offset so freshly created
                // characters (unequipped 素白中衣) survive turn 1 and clear the sparring drill.
                let sparring_offset = if star == ChallengeStar::Star1WuMinus {
                    6_500
                } else {
                    BPS_SCALE
                };
                let is_novice = star == ChallengeStar::Star1WuMinus;
                let tj_talents: &[(&str, u8)] = if is_novice { &[] } else { &[("tj_single_focus", 2)] };
                let xl_talents: &[(&str, u8)] = if is_novice { &[] } else { &[("xl_aoe_focus", 2)] };
                let pets0: &[(u64, &str)] = if is_novice { &[] } else { &[(41_001, "pet_cangyuan_chi")] };
                let to_allocs = |ts: &[(&str, u8)]| -> Vec<TalentAllocation> {
                    ts.iter()
                        .map(|(id, r)| TalentAllocation {
                            talent_id: (*id).to_string(),
                            rank: *r,
                        })
                        .collect()
                };
                let u0 = assemble_tiered_npc_unit(
                    data,
                    UnitRef { side: BattleSide::TeamB, slot: 0 },
                    "演武剑修",
                    ClassId::Tianjian,
                    &to_allocs(tj_talents),
                    &["art_pojun_sword", "art_guanri_cone"],
                    pets0,
                    star,
                    sparring_offset,
                    seed ^ 0xDA00_0001,
                )
                .map_err(|e| e.error_code())?;
                let u1 = assemble_tiered_npc_unit(
                    data,
                    UnitRef { side: BattleSide::TeamB, slot: 1 },
                    "演武雷使",
                    ClassId::Xuanlei,
                    &to_allocs(xl_talents),
                    &["art_lihuo_lamp", "art_suxue_cup"],
                    &[(41_002, "pet_yunling")],
                    star,
                    sparring_offset,
                    seed ^ 0xDA00_0002,
                )
                .map_err(|e| e.error_code())?;
                vec![u0, u1]
            }
        }
        DialogueChallengeKind::PetRealmHourlyBoss => {
            game_ai::build_pet_realm_guardian_squad_with_star(
                data,
                "azure_ward_guardians",
                star,
                BattleSide::TeamB,
                seed,
            )
        }
    };
    Ok(squad)
}
