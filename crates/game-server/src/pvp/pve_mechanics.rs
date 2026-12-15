//! Differentiated interactive PVE encounter assembly & per-turn AI dispatch for all 7 daily modes.

use game_ai::{
    build_convoy_escort_core_unit, build_convoy_raider_encounter_with_star,
    build_dao_sparring_encounter_with_star, build_five_peaks_encounter_with_star,
    build_hexagram_encounter_with_star, build_star_mansion_encounter_with_star,
    build_taixu_labyrinth_encounter_with_star, build_tower_floor_encounter_with_star,
    decide_convoy_raider_turn, decide_hexagram_sovereign_turn_with_star,
    decide_star_mansion_turn_with_star, five_peaks_stage_summary, BossScript, BossScriptRuntime,
    CombatProfile, HexagramEncounterKind, PlayerTelemetryTracker, StarMansionFormation,
    TeamDecisionPlanner, TeamTurnPlan,
};
use game_core::battle::EncounterRule;
use game_core::{BattleEngine, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData};
use shared_proto::{BattleEvent, BattleSide, GameErrorCode, UnitRef};

/// Per-battle enemy AI driver matching the exact daily gameplay mode.
pub(super) enum PveAiDriver {
    StarMansion(StarMansionFormation),
    Hexagram {
        tracker: PlayerTelemetryTracker,
    },
    BossScripted {
        script: BossScript,
        runtime: BossScriptRuntime,
    },
    TaixuMirage,
    TowerRegular,
    ConvoyRaider {
        escort_ref: UnitRef,
    },
    DaoSparring,
}

/// Complete encounter bundle emitted when launching a real-time interactive PVE battle.
pub(super) struct PveEncounterAssembly {
    pub extra_team_a_units: Vec<BattleUnitInit>,
    pub team_b_units: Vec<BattleUnitInit>,
    pub rules: Vec<EncounterRule>,
    pub summary: String,
    pub driver: PveAiDriver,
    pub stage_number: u8,
}

/// Optional contextual launch parameters passed from dungeon/tower/labyrinth/convoy flows.
#[derive(Debug, Clone, Copy, Default)]
pub struct InteractivePveOpts<'a> {
    pub stage_or_floor: Option<u8>,
    pub taixu_blessings: &'a [String],
    pub is_convoy_ambush: bool,
}

/// Assemble the unique enemy formation, encounter rules, HUD summary, and AI driver for a daily mode.
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_interactive_pve_encounter(
    data: &GameData,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    human_count: usize,
    lead_class: Option<ClassId>,
    occupied_team_a_slots: &[u8],
    opts: InteractivePveOpts<'_>,
    seed: u64,
) -> Result<PveEncounterAssembly, GameErrorCode> {
    if opts.is_convoy_ambush {
        let escort_slot = (0..5u8)
            .rev()
            .find(|s| !occupied_team_a_slots.contains(s))
            .unwrap_or(4);
        let escort_unit =
            build_convoy_escort_core_unit(data, BattleSide::TeamA, escort_slot, star, seed);
        let (team_b_units, rules, summary) = build_convoy_raider_encounter_with_star(
            data,
            star,
            BattleSide::TeamB,
            BattleSide::TeamA,
            escort_slot,
            seed,
        );
        return Ok(PveEncounterAssembly {
            extra_team_a_units: vec![escort_unit],
            team_b_units,
            rules,
            summary,
            driver: PveAiDriver::ConvoyRaider {
                escort_ref: UnitRef {
                    side: BattleSide::TeamA,
                    slot: escort_slot,
                },
            },
            stage_number: 1,
        });
    }

    match kind {
        DialogueChallengeKind::StarMansion => {
            let forms = [
                StarMansionFormation::AzureDragonControl,
                StarMansionFormation::WhiteTigerBurst,
                StarMansionFormation::VermilionBirdMagic,
                StarMansionFormation::BlackTortoiseCounter,
            ];
            let form = forms[(seed as usize) % forms.len()];
            let (team_b_units, rules, summary) =
                build_star_mansion_encounter_with_star(data, form, star, BattleSide::TeamB, seed);
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules,
                summary,
                driver: PveAiDriver::StarMansion(form),
                stage_number: 1,
            })
        }
        DialogueChallengeKind::HexagramTrial => {
            let kinds = [
                HexagramEncounterKind::QianHeaven,
                HexagramEncounterKind::KunEarth,
                HexagramEncounterKind::JiJiHarmony,
                HexagramEncounterKind::DaYouBlaze,
            ];
            let hk = kinds[(seed as usize) % kinds.len()];
            let (team_b_units, rules, summary) =
                build_hexagram_encounter_with_star(data, hk, star, BattleSide::TeamB, seed);
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules,
                summary,
                driver: PveAiDriver::Hexagram {
                    tracker: PlayerTelemetryTracker::new(),
                },
                stage_number: 1,
            })
        }
        DialogueChallengeKind::FivePeaksPurge => {
            let stage = opts.stage_or_floor.unwrap_or(1).clamp(1, 5);
            let (team_b_units, script) =
                build_five_peaks_encounter_with_star(data, stage, star, BattleSide::TeamB, seed);
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules: Vec::new(),
                summary: five_peaks_stage_summary(stage),
                driver: PveAiDriver::BossScripted {
                    script,
                    runtime: BossScriptRuntime::new(),
                },
                stage_number: stage,
            })
        }
        DialogueChallengeKind::TaixuLabyrinth => {
            let (team_b_units, rules, summary) = build_taixu_labyrinth_encounter_with_star(
                data,
                true,
                star,
                BattleSide::TeamB,
                BattleSide::TeamA,
                opts.taixu_blessings,
                seed,
            );
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules,
                summary,
                driver: PveAiDriver::TaixuMirage,
                stage_number: 1,
            })
        }
        DialogueChallengeKind::NineHeavensTower => {
            let floor = opts.stage_or_floor.unwrap_or(1).clamp(1, 50);
            let (team_b_units, script_opt, rules, summary) =
                build_tower_floor_encounter_with_star(data, floor, star, BattleSide::TeamB, seed);
            let driver = match script_opt {
                Some(script) => PveAiDriver::BossScripted {
                    script,
                    runtime: BossScriptRuntime::new(),
                },
                None => PveAiDriver::TowerRegular,
            };
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules,
                summary,
                driver,
                stage_number: floor,
            })
        }
        DialogueChallengeKind::DaoSparring | DialogueChallengeKind::PetRealmHourlyBoss => {
            let (team_b_units, rules, summary) = build_dao_sparring_encounter_with_star(
                data,
                star,
                BattleSide::TeamB,
                BattleSide::TeamA,
                human_count,
                lead_class,
                seed,
            );
            Ok(PveEncounterAssembly {
                extra_team_a_units: Vec::new(),
                team_b_units,
                rules,
                summary,
                driver: PveAiDriver::DaoSparring,
                stage_number: 1,
            })
        }
    }
}

/// Dispatch the tailored TeamB enemy AI for one turn, returning its plan + any BossScript banners.
pub(super) fn decide_pve_enemy_turn(
    driver: &mut PveAiDriver,
    engine: &mut BattleEngine,
    data: &GameData,
    star: ChallengeStar,
) -> (TeamTurnPlan, Vec<BattleEvent>) {
    let mut pre_events = Vec::new();
    let plan = match driver {
        PveAiDriver::StarMansion(form) => {
            decide_star_mansion_turn_with_star(engine, data, BattleSide::TeamB, *form, star)
        }
        PveAiDriver::Hexagram { tracker } => decide_hexagram_sovereign_turn_with_star(
            engine,
            data,
            BattleSide::TeamB,
            tracker,
            star,
        ),
        PveAiDriver::BossScripted { script, runtime } => {
            let prev_len = runtime.telegraphs.len();
            let plan = runtime.decide_boss_turn(engine, data, BattleSide::TeamB, script);
            for (idx, (_, banner)) in runtime.telegraphs[prev_len..].iter().enumerate() {
                let rule_id = runtime
                    .triggered_rule_ids
                    .get(prev_len + idx)
                    .map(|(_, id)| id.clone())
                    .unwrap_or_else(|| format!("boss_script_rule_{idx}"));
                pre_events.push(BattleEvent::MechanicTriggered {
                    rule_id,
                    banner: banner.clone(),
                    affected_units: vec![UnitRef {
                        side: BattleSide::TeamB,
                        slot: 0,
                    }],
                });
            }
            plan
        }
        PveAiDriver::ConvoyRaider { escort_ref } => {
            decide_convoy_raider_turn(engine, data, BattleSide::TeamB, *escort_ref, star)
        }
        PveAiDriver::TaixuMirage => {
            TeamDecisionPlanner::decide_team_turn(engine, data, BattleSide::TeamB, CombatProfile::GuildWarAllIn)
        }
        PveAiDriver::TowerRegular | PveAiDriver::DaoSparring => {
            TeamDecisionPlanner::decide_team_turn(engine, data, BattleSide::TeamB, CombatProfile::Balanced)
        }
    };
    (plan, pre_events)
}

/// Feed publicly emitted turn events into fair telemetry trackers (e.g. 六十四卦反制 AI).
pub(super) fn observe_pve_turn_events(
    driver: &mut PveAiDriver,
    turn: u16,
    events: &[BattleEvent],
) {
    if let PveAiDriver::Hexagram { tracker } = driver {
        tracker.observe_turn(BattleSide::TeamB, turn, events);
    }
}

/// Return the allied escort core `UnitRef` if this battle is a 灵舟护航守护战 (auto-defends every turn).
pub(super) const fn convoy_escort_unit(driver: &PveAiDriver) -> Option<UnitRef> {
    match driver {
        PveAiDriver::ConvoyRaider { escort_ref } => Some(*escort_ref),
        _ => None,
    }
}
