//! 九重问道塔 (Nine Heavens Tower — 10 Milestone Guardians: Floors 5..=50) powered by `crates/xiantier`.

use game_core::battle::EncounterRule;
use game_core::{assemble_tiered_npc_unit, BattleUnitInit, DeterministicRng};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData};
use shared_proto::{BattleSide, DeathExitPolicy, UnitRef};
use xiantier::{stage_offset_bps, BPS_SCALE};

use super::types::{BossActionDirective, BossRule, BossScript, BossTargetPolicy, BossTrigger};
use super::unit_builder::boss_unit_with_star;

pub const TOWER_GUARDIAN_FLOORS: [u8; 10] = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50];

/// Spawn the milestone Guardian Boss squad + `BossScript` for floors `5, 10, ..., 50`.
/// Legacy entry spawning a Nine Heavens Tower Guardian at its canonical default star (`3★ 丁`).
pub fn build_tower_guardian_encounter(
    data: &GameData,
    floor: u8,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    build_tower_guardian_encounter_with_star(data, floor, ChallengeStar::Star3Ding, side, seed)
}

/// Spawn the milestone Guardian Boss squad + `BossScript` for floors `5..=50` dressed & pet-matched to `star`.
pub fn build_tower_guardian_encounter_with_star(
    data: &GameData,
    floor: u8,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    let tier = ((floor.clamp(5, 50) / 5) as usize).clamp(1, 10);
    let stage_bps = stage_offset_bps(data, DialogueChallengeKind::NineHeavensTower, tier as u8, 10)
        .unwrap_or(BPS_SCALE);
    let scale = (stage_bps as f32) / (BPS_SCALE as f32);
    let mut rng = DeterministicRng::new(seed ^ (floor as u64 * 0x9999));

    let (title, boss_cls, mechanic_idx): (&str, ClassId, usize) = match tier {
        1 => ("问道第5层·青竹剑侍", ClassId::Tianjian, 0),
        2 => ("问道第10层·玄墨符师", ClassId::Lingxu, 1),
        3 => ("问道第15层·赤炎丹使", ClassId::Jishi, 2),
        4 => ("问道第20层·雷音鼓将", ClassId::Xuanlei, 3),
        5 => ("问道第25层·冰火双童", ClassId::Xuanlei, 4),
        6 => ("问道第30层·玄甲巨傀", ClassId::Tianjian, 5),
        7 => ("问道第35层·祭坛星官", ClassId::Xuanlei, 6),
        8 => ("问道第40层·四象护法", ClassId::Lingxu, 7),
        9 => ("问道第45层·太虚剑灵", ClassId::Tianjian, 8),
        _ => ("问道第50层·九霄玄尊", ClassId::Xuanlei, 9),
    };

    let mut units = vec![
        boss_unit_with_star(star, 
            data,
            side,
            0,
            boss_cls,
            title,
            scale * 1.18,
            &["art_pojun_sword", "art_lihuo_lamp", "art_fanhun_talisman"],
            &["pet_yunling", "pet_moyu_golem"],
            &mut rng,
        ),
        boss_unit_with_star(star, 
            data,
            side,
            1,
            ClassId::Tianjian,
            "守塔剑卫",
            scale * 0.85,
            &["art_fanhun_talisman"],
            &[],
            &mut rng,
        ),
        boss_unit_with_star(star, 
            data,
            side,
            2,
            ClassId::Xuanlei,
            "守塔雷侍",
            scale * 0.85,
            &[],
            &[],
            &mut rng,
        ),
        boss_unit_with_star(star, 
            data,
            side,
            3,
            ClassId::Jishi,
            "守塔灵医",
            scale * 0.82,
            &[],
            &[],
            &mut rng,
        ),
    ];

    let rules = match mechanic_idx {
        0 => vec![BossRule {
            id: "f05_guard_50".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 50 },
            one_shot: true,
            telegraph_banner: "【青竹剑意】守关剑侍半血激发剑心护体！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "counter_stance".into(),
                turns: 1,
                value: 25,
                bonus_rage: 15,
            },
        }],
        1 => vec![BossRule {
            id: "f10_speed_60".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 60 },
            one_shot: true,
            telegraph_banner: "【玄墨提速】符师激发风行提速阵！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "ally_spd_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 20,
            },
        }],
        2 => vec![BossRule {
            id: "f15_shield_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【丹火护元】丹使展开物防增益！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "patk_pdef_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 20,
            },
        }],
        3 => vec![
            BossRule {
                id: "f20_odd_counter".into(),
                trigger: BossTrigger::OnOddTurn,
                one_shot: false,
                telegraph_banner: "【雷鼓阳响】奇数回合防反强化！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "counter_stance".into(),
                    turns: 1,
                    value: 25,
                    bonus_rage: 0,
                },
            },
            BossRule {
                id: "f20_even_ward".into(),
                trigger: BossTrigger::OnEvenTurn,
                one_shot: false,
                telegraph_banner: "【雷鼓阴鸣】偶数回合法防强化！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "magic_dmg_reduce".into(),
                    turns: 1,
                    value: 35,
                    bonus_rage: 0,
                },
            },
        ],
        4 => vec![
            BossRule {
                id: "f25_twin_a".into(),
                trigger: BossTrigger::OnAllyDied { watched_slot: 0 },
                one_shot: false,
                telegraph_banner: "【冰火同心】双童尝试彼此复生！".into(),
                directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                    twin_a_slot: 0,
                    twin_b_slot: 1,
                },
            },
            BossRule {
                id: "f25_twin_b".into(),
                trigger: BossTrigger::OnAllyDied { watched_slot: 1 },
                one_shot: false,
                telegraph_banner: "【冰火同心】双童尝试彼此复生！".into(),
                directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                    twin_a_slot: 0,
                    twin_b_slot: 1,
                },
            },
        ],
        5 => vec![BossRule {
            id: "f30_summon_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【巨傀唤卫】玄甲巨傀召唤墨玉护法！".into(),
            directive: BossActionDirective::SummonGuardian {
                owner_slot: 0,
                loadout_slot: 1,
            },
        }],
        6 => {
            units[0].initial_rage = 65;
            vec![
                BossRule {
                    id: "f35_charge".into(),
                    trigger: BossTrigger::OnTurnInterval { every: 2, offset: 1 },
                    one_shot: false,
                    telegraph_banner: "【星官蓄怒】战意蓄能 +35，可被削怒打断！".into(),
                    directive: BossActionDirective::ApplyPhaseAura {
                        actor_slot: 0,
                        status_key: String::new(),
                        turns: 0,
                        value: 0,
                        bonus_rage: 35,
                    },
                },
                BossRule {
                    id: "f35_burst".into(),
                    trigger: BossTrigger::OnRageThreshold {
                        boss_slot: 0,
                        min_rage: 100,
                    },
                    one_shot: false,
                    telegraph_banner: "【星辉天降】星官倾泻离火双曜！".into(),
                    directive: BossActionDirective::ForceArtifact {
                        actor_slot: 0,
                        artifact_slot: 1,
                        target_policy: BossTargetPolicy::LowestHpEnemy,
                    },
                },
            ]
        }
        7 => vec![BossRule {
            id: "f40_aura_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【四象共振】护法开启双防灵阵！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "matk_mdef_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 30,
            },
        }],
        8 => vec![
            BossRule {
                id: "f45_aura_40".into(),
                trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 40 },
                one_shot: true,
                telegraph_banner: "【太虚剑魄】40% 血量激发高额暴怒！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "ally_patk_up".into(),
                    turns: 3,
                    value: 15,
                    bonus_rage: 50,
                },
            },
            BossRule {
                id: "f45_burst".into(),
                trigger: BossTrigger::OnRageThreshold {
                    boss_slot: 0,
                    min_rage: 100,
                },
                one_shot: false,
                telegraph_banner: "【太虚破军】剑灵倾泻破军双锋剑！".into(),
                directive: BossActionDirective::ForceArtifact {
                    actor_slot: 0,
                    artifact_slot: 0,
                    target_policy: BossTargetPolicy::LowestHpEnemy,
                },
            },
        ],
        _ => {
            units[0].initial_rage = 65;
            vec![
                BossRule {
                    id: "f50_summon_70".into(),
                    trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
                    one_shot: true,
                    telegraph_banner: "【九霄召卫·70%】玄尊唤出墨玉护法！".into(),
                    directive: BossActionDirective::SummonGuardian {
                        owner_slot: 0,
                        loadout_slot: 1,
                    },
                },
                BossRule {
                    id: "f50_phase_40".into(),
                    trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 40 },
                    one_shot: true,
                    telegraph_banner: "【九霄天劫·40%】玄尊法攻提升并积蓄战意！".into(),
                    directive: BossActionDirective::ApplyPhaseAura {
                        actor_slot: 0,
                        status_key: "matk_mdef_up".into(),
                        turns: 3,
                        value: 15,
                        bonus_rage: 45,
                    },
                },
                BossRule {
                    id: "f50_rage_burst".into(),
                    trigger: BossTrigger::OnRageThreshold {
                        boss_slot: 0,
                        min_rage: 110,
                    },
                    one_shot: false,
                    telegraph_banner: "【九霄离火】玄尊释放离火双曜灯！".into(),
                    directive: BossActionDirective::ForceArtifact {
                        actor_slot: 0,
                        artifact_slot: 1,
                        target_policy: BossTargetPolicy::HighestThreatEnemy,
                    },
                },
            ]
        }
    };

    let script = BossScript {
        encounter_id: format!("nine_heavens_floor_{floor:02}"),
        title: title.to_string(),
        rules,
    };
    (units, script)
}

/// Rotate one of 4 floor trial affixes (`疾风`/`坚壁`/`破法`/`连斩`) deterministically by floor number.
pub const fn tower_floor_affix(floor: u8) -> &'static str {
    const AFFIXES: [&str; 4] = ["疾风", "坚壁", "破法", "连斩"];
    AFFIXES[(floor as usize) % AFFIXES.len()]
}

/// Unified 九重问道塔 encounter builder for ANY floor `1..=50`:
/// - Milestone floors (`5, 10, ..., 50`): Guardian `BossScript` + floor affix + `TowerSwordIntentRamp` (turn 6+)
/// - Regular floors: 3 ExitOnDeath tower guards + rotating floor affix + brisk `TowerSwordIntentRamp` (turn 4+)
pub fn build_tower_floor_encounter_with_star(
    data: &GameData,
    floor: u8,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, Option<BossScript>, Vec<EncounterRule>, String) {
    let clamped = floor.clamp(1, 50);
    let affix = tower_floor_affix(clamped);

    if clamped.is_multiple_of(5) {
        let (mut units, script) = build_tower_guardian_encounter_with_star(data, clamped, star, side, seed);
        for (idx, u) in units.iter_mut().enumerate() {
            if idx == 0 {
                u.role_tag = Some("镇塔尊".into());
            } else {
                u.role_tag = Some("塔卫".into());
            }
            if clamped == 25 && idx <= 1 {
                u.death_policy = DeathExitPolicy::StayCorpse;
                u.role_tag = Some("双童".into());
            }
        }
        let rules = vec![EncounterRule::TowerSwordIntentRamp {
            side,
            floor: clamped,
            ramp_start_turn: 6,
            atk_pct_per_turn: 12,
            floor_affix: affix.into(),
        }];
        let summary = format!(
            "【问道第{clamped}层·{}】里程碑镇塔考官 + 「{affix}」层缀（第6回合起叠层问道剑意）；塔卫与召唤兽死亡即退场",
            script.title
        );
        return (units, Some(script), rules, summary);
    }

    let tier = ((clamped.saturating_sub(1) / 5) + 1).clamp(1, 10);
    let stage_bps = stage_offset_bps(data, DialogueChallengeKind::NineHeavensTower, tier, 10)
        .unwrap_or(BPS_SCALE);
    let mut enemies = Vec::with_capacity(3);
    for (i, cid) in [ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi]
        .into_iter()
        .enumerate()
    {
        let unit_seed = seed ^ ((clamped as u64) << 16) ^ ((i as u64 + 1) * 0x9E37_79B9);
        let mut u = assemble_tiered_npc_unit(
            data,
            UnitRef { side, slot: i as u8 },
            format!("问道{clamped}层·{affix}卫{}", i + 1),
            cid,
            &[],
            &[],
            &[],
            star,
            stage_bps,
            unit_seed,
        )
        .expect("canonical tower floor guard must assemble")
        .with_death_policy(DeathExitPolicy::ExitOnDeath)
        .with_role_tag("塔卫");
        crate::npc_smart::strip_wraith_from_npc_pets(&mut u);
        enemies.push(u);
    }
    let rules = vec![EncounterRule::TowerSwordIntentRamp {
        side,
        floor: clamped,
        ramp_start_turn: 4,
        atk_pct_per_turn: 15,
        floor_affix: affix.into(),
    }];
    let summary = format!(
        "【问道第{clamped}层·{affix}试炼】限时破塔：第4回合起塔卫每回合叠层「问道剑意」攻速暴涨；塔卫与召唤兽死亡即退场"
    );
    (enemies, None, rules, summary)
}
