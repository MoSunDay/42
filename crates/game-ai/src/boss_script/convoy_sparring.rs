//! Distinct daily encounter builders & AI for:
//! - 灵舟护航 (`spirit_convoy`): Escort-core 4-turn survival defense vs focus-fire raiders
//! - 论道演武 (`dao_sparring`): Dynamic class-mirror & 4-rubric tactical drill scoring

use game_core::battle::{BattleEngine, EncounterRule};
use game_core::{assemble_tiered_npc_unit, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData};
use shared_proto::{
    BattleSide, CombatStats, DeathExitPolicy, TalentAllocation, TurnCommand, UnitRef,
};
use xiantier::{resolve_tier_ai_preset, BPS_SCALE};

use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::npc_smart::strip_wraith_from_npc_pets;
use crate::utility::{TeamDecisionPlanner, TeamTurnPlan};

/// Build the allied `聚灵宝舟` escort core unit placed on `protect_side` at `slot`.
/// High durability, zero offensive power — the escort party must protect/shield/heal it for 4 turns!
pub fn build_convoy_escort_core_unit(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    star: ChallengeStar,
    seed: u64,
) -> BattleUnitInit {
    let gear = game_core::assemble_tiered_npc_stats_with_stage_offset(
        data,
        ClassId::Jishi,
        star,
        11_500,
        seed ^ 0xC047_0001,
    )
    .expect("canonical escort core stats must assemble");
    let st = CombatStats {
        hp: ((gear.stats.hp as f32) * 1.35).round() as u32,
        mp: 200,
        patk: 120,
        pdef: ((gear.stats.pdef as f32) * 1.15).round() as u32,
        matk: 120,
        mdef: ((gear.stats.mdef as f32) * 1.15).round() as u32,
        spd: 120,
        crit_pct: 0,
        seal_hit_pct: 0,
        seal_resist_pct: 40,
        heal_pct: 0,
    };
    let cls = data.class(ClassId::Lingxu).expect("lingxu class");
    let mut unit = BattleUnitInit::hero(
        UnitRef { side, slot },
        "聚灵宝舟·核心",
        ClassId::Lingxu,
        cls.hero_asset_id.clone(),
        st,
    )
    .with_death_policy(DeathExitPolicy::StayCorpse)
    .with_role_tag("灵舟");
    unit.initial_rage = 0;
    unit
}

/// Build the 灵舟护航 (`spirit_convoy`) ambush raider squad + 4-turn escort survival rule.
pub fn build_convoy_raider_encounter_with_star(
    data: &GameData,
    star: ChallengeStar,
    enemy_side: BattleSide,
    protect_side: BattleSide,
    escort_slot: u8,
    seed: u64,
) -> (Vec<BattleUnitInit>, Vec<EncounterRule>, String) {
    type RaiderSpec<'a> = (ClassId, &'a str, &'a [(&'a str, u8)], &'a [&'a str], &'a str);
    let specs: [RaiderSpec<'_>; 4] = [
        (
            ClassId::Tianjian,
            "劫舟煞首·断帆剑",
            &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
            &["art_pojun_sword", "art_guanri_cone"],
            "pet_cangyuan_chi",
        ),
        (
            ClassId::Tianjian,
            "劫舟先锋·裂桅刃",
            &[("tj_single_focus", 2)],
            &["art_guanri_cone"],
            "pet_cangyuan_chi",
        ),
        (
            ClassId::Xuanlei,
            "劫舟妖法·焚舟雷",
            &[("xl_single_burst", 2), ("xl_aoe_focus", 2)],
            &["art_lihuo_lamp"],
            "pet_jiuwei_fox",
        ),
        (
            ClassId::Lingxu,
            "劫舟诡封·锁舵使",
            &[("lx_seal_artifact", 2), ("lx_speed_mastery", 2)],
            &["art_suohun_bell", "art_chengfeng_seal"],
            "pet_yunling",
        ),
    ];

    let units: Vec<BattleUnitInit> = specs
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, arts, pet_id))| {
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let unit_seed = seed ^ 0xC047_8800 ^ ((slot as u64 + 1).wrapping_mul(0x9E37_79B9));
            let offset = if slot == 0 { 10_200 } else { 9_000 };
            let mut u = assemble_tiered_npc_unit(
                data,
                UnitRef {
                    side: enemy_side,
                    slot: slot as u8,
                },
                name,
                cid,
                &allocs,
                arts,
                &[(96_000 + slot as u64, pet_id)],
                star,
                offset,
                unit_seed,
            )
            .expect("canonical convoy raider unit must assemble")
            .with_death_policy(DeathExitPolicy::ExitOnDeath)
            .with_role_tag(if slot == 0 { "劫首" } else { "劫匪" });
            strip_wraith_from_npc_pets(&mut u);
            u
        })
        .collect();

    let rules = vec![EncounterRule::ConvoyEscortSurvival {
        protect_side,
        escort_slot,
        survive_turns: 4,
    }];
    let summary = "【灵舟护航】守护战：力保「聚灵宝舟」撑过4回合突围脱险（或全歼劫匪），宝舟损毁即败；劫匪与召唤兽死亡即退场".to_string();
    (units, rules, summary)
}

/// Raider AI for 灵舟护航: prioritizes attacking the escort core while sealers disrupt protectors.
pub fn decide_convoy_raider_turn(
    engine: &BattleEngine,
    data: &GameData,
    raider_side: BattleSide,
    escort_ref: UnitRef,
    star: ChallengeStar,
) -> TeamTurnPlan {
    let mut cfg = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn).with_aggressiveness(1.20);
    if let Ok(preset) = resolve_tier_ai_preset(data, star) {
        cfg = cfg.with_aggressiveness(xiantier::aggressiveness_factor(&preset).clamp(0.75, 1.40));
    }
    let mut plan = TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, raider_side, &cfg);
    let escort_alive = engine
        .unit(escort_ref)
        .is_some_and(|u| u.alive && !u.departed);
    if !escort_alive {
        return plan;
    }

    for (actor, action) in &mut plan.decisions {
        let Some(unit) = engine.unit(*actor) else { continue };
        // Non-sealer raiders & pets strongly focus the escort core (`聚灵宝舟`)
        if unit.class_id == Some(ClassId::Lingxu) {
            continue;
        }
        match &mut action.command {
            TurnCommand::BasicAttack { target } => {
                *target = escort_ref;
                action.reason = "convoy_raider_focus_escort";
            }
            TurnCommand::UseSkill { skill_id, target }
                if data.skill(skill_id).is_some_and(|sk| {
                    matches!(
                        sk.target,
                        game_data::TargetScope::EnemySingle | game_data::TargetScope::EnemyMulti
                    )
                }) =>
            {
                *target = escort_ref;
                action.reason = "convoy_raider_skill_escort";
            }
            _ => {}
        }
    }
    plan
}

/// Deterministically pick one of 4 distinct tactical drill rubrics for 论道演武 (`dao_sparring`).
pub fn pick_sparring_trial_kind(seed: u64) -> &'static str {
    const TRIALS: [&str; 4] = [
        "cleanse_counter",
        "rage_denial",
        "focus_execute",
        "protect_guard",
    ];
    TRIALS[(seed as usize) % TRIALS.len()]
}

/// Build the dynamic mirrored + tactical-rubric 论道演武 (`dao_sparring`) encounter.
#[allow(clippy::too_many_arguments)]
pub fn build_dao_sparring_encounter_with_star(
    data: &GameData,
    star: ChallengeStar,
    enemy_side: BattleSide,
    player_side: BattleSide,
    human_count: usize,
    lead_class: Option<ClassId>,
    seed: u64,
) -> (Vec<BattleUnitInit>, Vec<EncounterRule>, String) {
    let trial_kind = pick_sparring_trial_kind(seed);
    let (trial_label, mirror_cls) = match trial_kind {
        "cleanse_counter" => ("破封反制考", ClassId::Lingxu),
        "rage_denial" => ("控怒断大考", ClassId::Xuanlei),
        "focus_execute" => ("集火点杀考", ClassId::Tianjian),
        _ => ("援护守卫考", ClassId::Tianjian),
    };
    let primary_mirror = lead_class.unwrap_or(mirror_cls);
    let is_novice = star == ChallengeStar::Star1WuMinus;
    let offset_bps = if is_novice && human_count < 3 {
        6_500
    } else {
        BPS_SCALE
    };

    let mut roster: Vec<(ClassId, String, &'static str, &'static str)> = vec![
        (
            primary_mirror,
            format!("演武镜像·{}", class_zh_short(primary_mirror)),
            "镜像",
            "pet_cangyuan_chi",
        ),
        (
            mirror_cls,
            format!("考官傀儡·{trial_label}"),
            "考官",
            "pet_jiuwei_fox",
        ),
    ];
    if human_count >= 3 {
        roster.push((ClassId::Lingxu, "演武教习·灵虚".into(), "演武傀", "pet_yunling"));
        roster.push((ClassId::Jishi, "演武教习·济世".into(), "演武傀", "pet_xuanjia_turtle"));
    }

    let units: Vec<BattleUnitInit> = roster
        .into_iter()
        .enumerate()
        .map(|(slot, (cid, name, role_tag, pet_id))| {
            let talents: Vec<TalentAllocation> = if is_novice {
                Vec::new()
            } else {
                match cid {
                    ClassId::Tianjian => vec![TalentAllocation { talent_id: "tj_single_focus".into(), rank: 2 }],
                    ClassId::Xuanlei => vec![TalentAllocation { talent_id: "xl_aoe_focus".into(), rank: 2 }],
                    ClassId::Lingxu => vec![TalentAllocation { talent_id: "lx_speed_mastery".into(), rank: 2 }],
                    ClassId::Jishi => vec![TalentAllocation { talent_id: "js_group_heal".into(), rank: 2 }],
                }
            };
            let pets: Vec<(u64, &str)> = if is_novice && slot > 0 {
                Vec::new()
            } else {
                vec![(97_000 + slot as u64, pet_id)]
            };
            let arts: &[&str] = if is_novice {
                &[]
            } else if trial_kind == "rage_denial" && slot == 1 {
                &["art_lihuo_lamp", "art_suohun_bell"]
            } else {
                &["art_pojun_sword", "art_liangyi_mirror"]
            };
            let unit_seed = seed ^ 0xDA05_0000 ^ ((slot as u64 + 1).wrapping_mul(0xD1B5_4A32));
            let mut u = assemble_tiered_npc_unit(
                data,
                UnitRef {
                    side: enemy_side,
                    slot: slot as u8,
                },
                &name,
                cid,
                &talents,
                arts,
                &pets,
                star,
                offset_bps,
                unit_seed,
            )
            .expect("canonical dao sparring unit must assemble")
            .with_death_policy(DeathExitPolicy::ExitOnDeath)
            .with_role_tag(role_tag);
            if trial_kind == "rage_denial" && slot == 1 {
                u.initial_rage = 110;
            }
            strip_wraith_from_npc_pets(&mut u);
            u
        })
        .collect();

    let rules = vec![EncounterRule::DaoSparringTrial {
        player_side,
        trial_kind: trial_kind.into(),
        target_score: 2,
    }];
    let summary = format!(
        "【论道演武·{trial_label}】动态镜像+战术考题：达成对应战术动作解锁「演武悟道」(+20%伤害/+25怒)，免耗法器充能；傀儡与召唤兽死亡即退场"
    );
    (units, rules, summary)
}

const fn class_zh_short(cid: ClassId) -> &'static str {
    match cid {
        ClassId::Lingxu => "灵虚",
        ClassId::Tianjian => "天剑",
        ClassId::Xuanlei => "玄雷",
        ClassId::Jishi => "济世",
    }
}
