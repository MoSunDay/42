use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{
    compute_character_base_stats, ArtifactInstance, ArtifactLoadout, BattleEngine, BattleInitState,
    BattleUnitInit, DeterministicRng, SkillBuild, StatusEffect,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, TalentAllocation, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn hero(data: &GameData, side: BattleSide, slot: u8, cid: ClassId, name: &str) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, cid).unwrap();
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
}

#[test]
fn lingxu_snipes_high_rage_with_suohun_bell_and_cleanses_sealed_healer() {
    let data = GameData::load_embedded().unwrap();

    // 1. Snipe enemy healer at 140 rage with 锁魂镇岳铃
    let mut lx_art = ArtifactLoadout::new();
    lx_art
        .equip(
            &data,
            ArtifactInstance::new(&data, 1, "art_suohun_bell", Grade::Yi, 6).unwrap(),
            0,
        )
        .unwrap();
    let mut lx = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚").with_artifacts(lx_art);
    lx.initial_rage = 80;

    let mut enemy_js = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "满怒敌医");
    enemy_js.initial_rage = 140;
    let enemy_tj = hero(&data, BattleSide::TeamB, 1, ClassId::Tianjian, "敌剑");

    let eng = BattleEngine::new(
        BattleInitState::new(
            1801,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            11,
            vec![lx, enemy_js, enemy_tj],
        ),
        &data,
    )
    .unwrap();
    let plan = TeamDecisionPlanner::decide_team_turn(
        &eng,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    assert_eq!(
        plan.decisions[0].1.command,
        TurnCommand::UseArtifact {
            artifact_slot: 0,
            target: uref(BattleSide::TeamB, 0)
        },
        "Lingxu must prioritize 锁魂镇岳铃 against 140-rage healer, got {:?}",
        plan.decisions[0].1
    );

    // 2. When ally Jishi healer is sealed (no suohun bell), Lingxu prioritizes 澄心道诀 cleanse!
    let lx2 = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
    let mut sealed_js = hero(&data, BattleSide::TeamA, 1, ClassId::Jishi, "被封医");
    sealed_js
        .initial_statuses
        .push(StatusEffect::new("seal_both", 2, 0));
    let en = hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "敌剑");
    let eng2 = BattleEngine::new(
        BattleInitState::new(
            1802,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            12,
            vec![lx2, sealed_js, en],
        ),
        &data,
    )
    .unwrap();
    let plan2 = TeamDecisionPlanner::decide_team_turn(
        &eng2,
        &data,
        BattleSide::TeamA,
        CombatProfile::Balanced,
    );
    assert_eq!(
        plan2.decisions[0].1.command,
        TurnCommand::UseSkill {
            skill_id: "lingxu_chengxin_cleanse".into(),
            target: uref(BattleSide::TeamA, 1),
        }
    );
}

#[test]
fn xuanlei_counters_enemy_liangyi_mirror_by_breaking_shields_or_charging_focus() {
    let data = GameData::load_embedded().unwrap();

    // Case A: Enemy side has 两仪玄光镜 (magic_dmg_reduce) and NO shield -> Xuanlei pivots to 聚灵归元!
    let xl = hero(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "玄雷");
    let mut enemies = Vec::new();
    for slot in 0..3u8 {
        let mut e = hero(&data, BattleSide::TeamB, slot, ClassId::Jishi, "敌众");
        e.initial_statuses
            .push(StatusEffect::new("magic_dmg_reduce", 3, 40));
        enemies.push(e);
    }
    let mut units_a = vec![xl.clone()];
    units_a.extend(enemies.clone());
    let eng_a = BattleEngine::new(
        BattleInitState::new(
            1803,
            BattleContext::PvpWild {
                map_id: "M07".into(),
            },
            13,
            units_a,
        ),
        &data,
    )
    .unwrap();
    let plan_a = TeamDecisionPlanner::decide_team_turn(
        &eng_a,
        &data,
        BattleSide::TeamA,
        CombatProfile::Balanced,
    );
    assert_eq!(
        plan_a.decisions[0].1.command,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_spirit_focus".into(),
            target: uref(BattleSide::TeamA, 0),
        },
        "Xuanlei should charge 聚灵归元 against active 两仪玄光镜 instead of wasting AoE, got {:?}",
        plan_a.decisions[0].1
    );

    // Case B: Enemy has active shield -> Xuanlei chooses 风雷破盾 (2x shield breaker)
    let mut xl_buffed = xl;
    xl_buffed
        .initial_statuses
        .push(StatusEffect::new("matk_crit_up", 2, 25));
    enemies[1].initial_shield = 900;
    let mut units_b = vec![xl_buffed];
    units_b.extend(enemies);
    let eng_b = BattleEngine::new(
        BattleInitState::new(
            1804,
            BattleContext::PvpWild {
                map_id: "M07".into(),
            },
            14,
            units_b,
        ),
        &data,
    )
    .unwrap();
    let plan_b = TeamDecisionPlanner::decide_team_turn(
        &eng_b,
        &data,
        BattleSide::TeamA,
        CombatProfile::Balanced,
    );
    assert_eq!(
        plan_b.decisions[0].1.command,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_shield_breaker".into(),
            target: uref(BattleSide::TeamB, 1),
        }
    );
}

#[test]
fn jishi_five_tier_crisis_triggers_guixu_gourd_mass_revive_and_taiqing_cleanse() {
    let data = GameData::load_embedded().unwrap();

    // Tier 1: 3 fallen allies + 归墟造化葫 (150 rage) -> desperate full-team resurrection!
    let mut art = ArtifactLoadout::new();
    art.equip(
        &data,
        ArtifactInstance::new(&data, 10, "art_guixu_gourd", Grade::Jia, 5).unwrap(),
        0,
    )
    .unwrap();
    let mut js = hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, "济世").with_artifacts(art);
    js.initial_rage = 150;
    let mut units = vec![js];
    for slot in 1..=3u8 {
        let mut dead = hero(&data, BattleSide::TeamA, slot, ClassId::Tianjian, "倒地友");
        dead.initial_hp = Some(0);
        units.push(dead);
    }
    units.push(hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "敌剑"));

    let eng = BattleEngine::new(
        BattleInitState::new(
            1805,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M10".into(),
            },
            15,
            units,
        ),
        &data,
    )
    .unwrap();
    let plan = TeamDecisionPlanner::decide_team_turn(
        &eng,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    assert_eq!(
        plan.decisions[0].1.command,
        TurnCommand::UseArtifact {
            artifact_slot: 0,
            target: uref(BattleSide::TeamA, 0),
        }
    );

    // Tier 3: 2 sealed allies + 太清净露瓶 (150 rage) -> cleanses entire team!
    let mut art2 = ArtifactLoadout::new();
    art2.equip(
        &data,
        ArtifactInstance::new(&data, 11, "art_taiqing_vase", Grade::Jia, 5).unwrap(),
        0,
    )
    .unwrap();
    let mut js2 = hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, "济世").with_artifacts(art2);
    js2.initial_rage = 150;
    let mut al1 = hero(&data, BattleSide::TeamA, 1, ClassId::Tianjian, "封友甲");
    al1.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));
    let mut al2 = hero(&data, BattleSide::TeamA, 2, ClassId::Xuanlei, "封友乙");
    al2.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));
    let en = hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, "敌封");

    let eng2 = BattleEngine::new(
        BattleInitState::new(
            1806,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M08".into(),
            },
            16,
            vec![js2, al1, al2, en],
        ),
        &data,
    )
    .unwrap();
    let plan2 = TeamDecisionPlanner::decide_team_turn(
        &eng2,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    let js2_cmd = plan2
        .decisions
        .iter()
        .find(|(u, _)| *u == uref(BattleSide::TeamA, 0))
        .map(|(_, a)| a.command.clone())
        .unwrap();
    assert_eq!(
        js2_cmd,
        TurnCommand::UseArtifact {
            artifact_slot: 0,
            target: uref(BattleSide::TeamA, 0),
        }
    );
}

#[test]
fn strategy_config_focus_role_and_profiles_produce_observable_tactical_divergence() {
    let data = GameData::load_embedded().unwrap();

    // 1. focus_role shifts Tianjian single-target burst between enemy Jishi vs enemy Xuanlei
    let mut tj = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "剑客");
    tj.stats.spd = 600;
    let en_js = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "敌医");
    let en_xl = hero(&data, BattleSide::TeamB, 1, ClassId::Xuanlei, "敌法");
    let eng = BattleEngine::new(
        BattleInitState::new(
            1807,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            17,
            vec![tj, en_js, en_xl],
        ),
        &data,
    )
    .unwrap();

    let focus_js = StrategyConfig::from_profile(CombatProfile::Balanced)
        .with_focus_role(ClassId::Jishi);
    let focus_xl = StrategyConfig::from_profile(CombatProfile::Balanced)
        .with_focus_role(ClassId::Xuanlei);

    let p_js = TeamDecisionPlanner::decide_team_turn_with_strategy(&eng, &data, BattleSide::TeamA, &focus_js);
    let p_xl = TeamDecisionPlanner::decide_team_turn_with_strategy(&eng, &data, BattleSide::TeamA, &focus_xl);

    let extract_target = |cmd: &TurnCommand| match cmd {
        TurnCommand::UseSkill { target, .. } | TurnCommand::BasicAttack { target } => Some(*target),
        _ => None,
    };
    assert_eq!(extract_target(&p_js.decisions[0].1.command), Some(uref(BattleSide::TeamB, 0)));
    assert_eq!(extract_target(&p_xl.decisions[0].1.command), Some(uref(BattleSide::TeamB, 1)));

    // 2. Conservative (low-charge wild PVP) vs GuildWarAllIn artifact spending divergence
    let mut art = ArtifactLoadout::new();
    art.equip(
        &data,
        ArtifactInstance::new(&data, 20, "art_pojun_sword", Grade::Yi, 2).unwrap(), // low charges = 2!
        0,
    )
    .unwrap();
    let mut tj2 = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "剑客").with_artifacts(art);
    tj2.initial_rage = 100;
    let en_healthy = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "满血敌");
    let eng2 = BattleEngine::new(
        BattleInitState::new(
            1808,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            18,
            vec![tj2, en_healthy],
        ),
        &data,
    )
    .unwrap();

    let p_con = TeamDecisionPlanner::decide_team_turn(&eng2, &data, BattleSide::TeamA, CombatProfile::Conservative);
    let p_all = TeamDecisionPlanner::decide_team_turn(&eng2, &data, BattleSide::TeamA, CombatProfile::GuildWarAllIn);
    assert!(
        !matches!(p_con.decisions[0].1.command, TurnCommand::UseArtifact { .. }),
        "Conservative wild-PVP should save low-charge 破军双锋剑 on non-lethal turn"
    );
    assert!(
        matches!(p_all.decisions[0].1.command, TurnCommand::UseArtifact { .. }),
        "GuildWarAllIn should fire 破军双锋剑 aggressively"
    );
}

#[test]
fn engineered_four_class_ai_achieves_at_least_98_pct_winrate_vs_random_5v5_team() {
    let data = GameData::load_embedded().unwrap();
    let lineup = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];

    let total_matches = 100usize;
    let mut ai_wins = 0usize;

    for m in 0..total_matches {
        let seed = 2026_1800 + (m as u64) * 37;
        let mut units = Vec::with_capacity(10);
        for (slot, &cid) in lineup.iter().enumerate() {
            let build = match cid {
                ClassId::Lingxu => SkillBuild::validate_and_create(
                    &data,
                    cid,
                    &[
                        TalentAllocation { talent_id: "lx_seal_artifact".into(), rank: 2 },
                        TalentAllocation { talent_id: "lx_speed_mastery".into(), rank: 3 },
                    ],
                )
                .unwrap(),
                ClassId::Tianjian => SkillBuild::validate_and_create(
                    &data,
                    cid,
                    &[
                        TalentAllocation { talent_id: "tj_single_focus".into(), rank: 3 },
                        TalentAllocation { talent_id: "tj_execute_fury".into(), rank: 2 },
                    ],
                )
                .unwrap(),
                ClassId::Xuanlei => SkillBuild::validate_and_create(
                    &data,
                    cid,
                    &[
                        TalentAllocation { talent_id: "xl_aoe_focus".into(), rank: 3 },
                        TalentAllocation { talent_id: "xl_combo_surge".into(), rank: 2 },
                    ],
                )
                .unwrap(),
                ClassId::Jishi => SkillBuild::validate_and_create(
                    &data,
                    cid,
                    &[
                        TalentAllocation { talent_id: "js_group_heal".into(), rank: 3 },
                        TalentAllocation { talent_id: "js_phys_immune_ward".into(), rank: 2 },
                    ],
                )
                .unwrap(),
            };
            units.push(
                hero(&data, BattleSide::TeamA, slot as u8, cid, "智甲").with_build(build.clone()),
            );
            units.push(
                hero(&data, BattleSide::TeamB, slot as u8, cid, "乱乙").with_build(build),
            );
        }

        let mut eng = BattleEngine::new(
            BattleInitState::new(
                m as u64 + 1,
                BattleContext::GuildWar {
                    war_epoch: 1,
                    map_id: "M06".into(),
                },
                seed,
                units,
            ),
            &data,
        )
        .unwrap();

        let mut rand_bot = DeterministicRng::new(seed ^ 0xBEEF);

        while !eng.is_finished() {
            // TeamA: Engineered 4-class AI + TeamBlackboard
            let plan = TeamDecisionPlanner::decide_team_turn(
                &eng,
                &data,
                BattleSide::TeamA,
                CombatProfile::GuildWarAllIn,
            );
            for (u_ref, act) in plan.decisions {
                let _ = eng.submit_command(u_ref, act.command);
            }

            // TeamB: Random legal command bot
            let alive_a = eng.alive_units_on_side(BattleSide::TeamA);
            let alive_b = eng.alive_units_on_side(BattleSide::TeamB);
            for &b_ref in &alive_b {
                let cmd = if rand_bot.gen_index(4) == 0 {
                    TurnCommand::Defend
                } else if rand_bot.gen_index(3) == 0 && !alive_a.is_empty() {
                    TurnCommand::BasicAttack {
                        target: alive_a[rand_bot.gen_index(alive_a.len())],
                    }
                } else if let Some(cid) = eng.unit(b_ref).and_then(|u| u.class_id) {
                    let cls = data.class(cid).unwrap();
                    let core: Vec<_> = cls
                        .skills
                        .iter()
                        .filter(|s| s.required_talent.is_none())
                        .collect();
                    let sk = core[rand_bot.gen_index(core.len())];
                    let target = match sk.target {
                        game_data::TargetScope::AllySingle
                        | game_data::TargetScope::AllyMulti
                        | game_data::TargetScope::AllyAll
                        | game_data::TargetScope::SelfOnly => {
                            alive_b[rand_bot.gen_index(alive_b.len())]
                        }
                        _ => alive_a[rand_bot.gen_index(alive_a.len())],
                    };
                    TurnCommand::UseSkill {
                        skill_id: sk.id.clone(),
                        target,
                    }
                } else {
                    TurnCommand::Defend
                };
                let _ = eng.submit_command(b_ref, cmd);
            }

            let res = eng.resolve_turn(&data).unwrap();
            if res.finished && res.winner == Some(BattleSide::TeamA) {
                ai_wins += 1;
            }
        }
    }

    assert!(
        ai_wins >= 98,
        "Engineered 4-class AI must beat random 5v5 >= 98% of matches, got {ai_wins}/{total_matches}"
    );
}
