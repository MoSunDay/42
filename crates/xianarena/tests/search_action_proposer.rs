use game_ai::{DecisionBudget, PartialBattleView};
use game_core::battle::{apply_or_refresh_status, BattleEngine, BattleInitState};
use game_data::GameData;
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::search::{JointActionProposer, MacroComboKind, ProposalConfig};

fn build_guild_war_engine(
    data: &GameData,
    comp_a: TeamCompPreset,
    comp_b: TeamCompPreset,
    seed: u64,
) -> BattleEngine {
    let specs_a = comp_a.build_team_specs(GearTierPreset::SafeLv6);
    let specs_b = comp_b.build_team_specs(GearTierPreset::SafeLv6);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64 * 17)
                .unwrap()
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 500 + slot as u64 * 23,
            )
            .unwrap()
            .unit_init,
        );
    }
    let init = BattleInitState::new(
        seed,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).unwrap()
}

#[test]
fn legal_enumerator_is_100_pct_legal_and_compresses_10v10_branching_explosion() {
    let data = GameData::load_embedded().unwrap();
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    for (idx, &comp) in comps.iter().enumerate() {
        let mut engine = build_guild_war_engine(&data, comp, comps[(idx + 1) % 4], 2026_1300 + idx as u64);
        let cfg = ProposalConfig {
            per_unit_top_k: 5,
            max_joint_candidates: 16,
            sampling_temperature: 22.0,
            include_pre_cleanse_combos: true,
            seed: 9001 + idx as u64,
        };

        // Check both Turn-1 opening and a mid-battle state with injuries/seals/dead pets
        for step in 0..2 {
            let proposal =
                JointActionProposer::propose_team_candidates(&engine, &data, BattleSide::TeamA, &cfg);
            let view = PartialBattleView::new(
                &engine,
                &data,
                BattleSide::TeamA,
                DecisionBudget::realtime_npc(77),
            );

            assert!(!proposal.unit_spaces.is_empty());
            for sp in &proposal.unit_spaces {
                assert!(!sp.strict_legal_actions.is_empty());
                assert!(!sp.pruned_top_k.is_empty());
                for act in &sp.strict_legal_actions {
                    assert!(
                        view.is_command_legal(sp.actor, &act.command),
                        "strict legal action {:?} for {:?} must satisfy authoritative BattleEngine legality",
                        act.command,
                        sp.actor
                    );
                }
            }

            if step == 0 {
                // Full 10-unit 10v10 opening Cartesian product easily exceeds 10^10!
                assert!(
                    proposal.naive_cartesian_log10 >= 10.0,
                    "expected massive 10v10 branching factor >= 10^10, got 10^{:.2}",
                    proposal.naive_cartesian_log10
                );
            }
            assert!(
                !proposal.joint_candidates.is_empty() && proposal.joint_candidates.len() <= 16
            );

            // Normalized prior probabilities must sum to 1.0
            let prob_sum: f32 = proposal.joint_candidates.iter().map(|c| c.prior_prob).sum();
            assert!((prob_sum - 1.0).abs() < 1e-3, "prior_prob sum={prob_sum}");

            // Every proposed joint candidate must resolve cleanly inside BattleEngine
            let mut scratch = Vec::new();
            for cand in &proposal.joint_candidates {
                let mut sim = engine.clone_for_fair_simulation(42);
                for (u, cmd) in &cand.commands {
                    sim.submit_command(*u, cmd.clone())
                        .expect("proposed joint command must be accepted by BattleEngine");
                }
                sim.resolve_turn_headless(&data, &mut scratch)
                    .expect("joint candidate must resolve cleanly");
            }

            // Advance 1 turn to inspect a mid-battle state
            if let Some(first) = proposal.joint_candidates.first() {
                for (u, cmd) in &first.commands {
                    let _ = engine.submit_command(*u, cmd.clone());
                }
            }
            let opp = JointActionProposer::propose_team_candidates(&engine, &data, BattleSide::TeamB, &cfg);
            if let Some(first) = opp.joint_candidates.first() {
                for (u, cmd) in &first.commands {
                    let _ = engine.submit_command(*u, cmd.clone());
                }
            }
            let _ = engine.resolve_turn_headless(&data, &mut scratch).unwrap();
        }
    }
}

#[test]
fn pre_cleanse_combo_actually_unlocks_and_executes_sealed_hero_skill_same_turn() {
    let data = GameData::load_embedded().unwrap();
    let mut engine = build_guild_war_engine(
        &data,
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        2026_1350,
    );

    // Slot 1 is Tianjian (hero), Slot 5 is Yunling (speed support pet, faster than Tianjian!)
    let tianjian = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };
    let yunling = UnitRef {
        side: BattleSide::TeamA,
        slot: 5,
    };
    // Ensure Yunling strictly outspeeds Tianjian and seal Tianjian with seal_both
    if let Some(p) = engine.unit_mut(yunling) {
        p.stats.spd = 1200;
    }
    if let Some(tj) = engine.unit_mut(tianjian) {
        apply_or_refresh_status(&mut tj.statuses, "seal_both", 2, 0);
    }

    let cfg = ProposalConfig::default();
    let proposal =
        JointActionProposer::propose_team_candidates(&engine, &data, BattleSide::TeamA, &cfg);

    let combo_cand = proposal
        .joint_candidates
        .iter()
        .find(|c| {
            c.combo_kind == Some(MacroComboKind::SpeedPetPreCleanseAndCast)
                && c.commands.iter().any(|(u, cmd)| {
                    *u == tianjian && matches!(cmd, TurnCommand::UseSkill { .. } | TurnCommand::UseArtifact { .. })
                })
        })
        .expect("proposer must recall SpeedPetPreCleanseAndCast unlocking sealed Tianjian's skill!");

    // Execute the exact recalled combo inside BattleEngine and verify Tianjian casts on the VERY SAME TURN!
    let mut sim = engine.clone_for_fair_simulation(2026);
    for (u, cmd) in &combo_cand.commands {
        sim.submit_command(*u, cmd.clone()).unwrap();
    }
    let res = sim.resolve_turn(&data).unwrap();
    let tj_casted = res.events.iter().any(|ev| {
        matches!(
            ev,
            BattleEvent::SkillCast { actor, .. } | BattleEvent::ArtifactCast { actor, .. }
                if *actor == tianjian
        )
    });
    assert!(
        tj_casted,
        "sealed Tianjian must actually cast skill/artifact in the SAME turn after Yunling pre-cleanse!"
    );
}

#[test]
fn fifty_six_crafted_10v10_tactical_scenarios_achieve_at_least_98_pct_combo_recall() {
    let data = GameData::load_embedded().unwrap();
    let cfg = ProposalConfig {
        per_unit_top_k: 5,
        max_joint_candidates: 16,
        sampling_temperature: 22.0,
        include_pre_cleanse_combos: true,
        seed: 2026_1399,
    };

    let mut total = 0usize;
    let mut recalled = 0usize;

    // Family 1 (7 scenarios): SpeedPetPreCleanseAndCast
    for v in 0..7u64 {
        let comp = if v % 2 == 0 {
            TeamCompPreset::FlexLingxu
        } else {
            TeamCompPreset::FlexTianjian
        };
        let mut eng = build_guild_war_engine(&data, comp, TeamCompPreset::FlexXuanlei, 100 + v);
        let hero_slot = (1 + (v % 3)) as u8; // Tianjian, Xuanlei, or Jishi
        let sealed_hero = UnitRef {
            side: BattleSide::TeamA,
            slot: hero_slot,
        };
        let yunling = UnitRef {
            side: BattleSide::TeamA,
            slot: 5,
        };
        if let Some(p) = eng.unit_mut(yunling) {
            p.stats.spd = 1300;
        }
        if let Some(h) = eng.unit_mut(sealed_hero) {
            let key = if v % 3 == 0 {
                "seal_both"
            } else if v % 3 == 1 {
                "seal_magic_and_shred"
            } else {
                "seal_artifact"
            };
            apply_or_refresh_status(&mut h.statuses, key, 2, 0);
            h.rage = 150;
            if v % 3 == 2 {
                h.hp = h.stats.hp / 2;
            }
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop.joint_candidates.iter().any(|c| {
            c.combo_kind == Some(MacroComboKind::SpeedPetPreCleanseAndCast)
                && c.commands.iter().any(|(u, cmd)| {
                    *u == sealed_hero
                        && matches!(cmd, TurnCommand::UseSkill { .. } | TurnCommand::UseArtifact { .. })
                })
        });
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 2 (7 scenarios): TurtleReviveAndSustain
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            200 + v,
        );
        let dead_slot = (v % 3) as u8; // Lingxu, Tianjian, or Xuanlei fallen
        let dead_ref = UnitRef {
            side: BattleSide::TeamA,
            slot: dead_slot,
        };
        if let Some(u) = eng.unit_mut(dead_ref) {
            u.hp = 0;
            u.alive = false;
        }
        // Injure other allies so Jishi heals while Turtle revives
        for s in 0..5u8 {
            if s != dead_slot {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: s,
                }) {
                    u.hp = (u.stats.hp as f32 * (0.45 + 0.04 * (v % 4) as f32)) as u32;
                }
            }
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop.joint_candidates.iter().any(|c| {
            c.combo_kind == Some(MacroComboKind::TurtleReviveAndSustain)
                && c.commands.iter().any(|(u, cmd)| {
                    u.slot >= 5
                        && matches!(cmd, TurnCommand::UseMedicine { medicine_id, target }
                            if medicine_id == "med_revive_s" && *target == dead_ref)
                })
        });
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 3 (7 scenarios): GuardianProtectAndCarryBurst
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            300 + v,
        );
        let carry_slot = if v % 2 == 0 { 1 } else { 2 }; // Tianjian or Xuanlei at critical HP
        let carry = UnitRef {
            side: BattleSide::TeamA,
            slot: carry_slot,
        };
        if let Some(u) = eng.unit_mut(carry) {
            u.hp = (u.stats.hp as f32 * (0.24 + 0.04 * (v % 5) as f32)) as u32;
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop.joint_candidates.iter().any(|c| {
            c.combo_kind == Some(MacroComboKind::GuardianProtectAndCarryBurst)
                && c.commands.iter().any(|(_, cmd)| {
                    matches!(cmd, TurnCommand::Protect { ally } if *ally == carry)
                        || matches!(cmd, TurnCommand::UseSkill { skill_id, target }
                            if skill_id == "jishi_phys_ward" && *target == carry)
                })
        });
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 4 (7 scenarios): HumanPetFocusExecution
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexTianjian,
            TeamCompPreset::FlexXuanlei,
            400 + v,
        );
        let target_slot = (v % 4) as u8;
        let target = UnitRef {
            side: BattleSide::TeamB,
            slot: target_slot,
        };
        if let Some(e) = eng.unit_mut(target) {
            e.hp = (e.stats.hp as f32 * (0.28 + 0.04 * (v % 5) as f32)) as u32;
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop.joint_candidates.iter().any(|c| {
            c.combo_kind == Some(MacroComboKind::HumanPetFocusExecution) && {
                let hero_hits = c.commands.iter().any(|(u, cmd)| {
                    u.slot < 5 && matches!(cmd,
                        TurnCommand::UseSkill { target: t, .. }
                        | TurnCommand::UseArtifact { target: t, .. }
                        | TurnCommand::BasicAttack { target: t } if *t == target)
                });
                let pet_hits = c.commands.iter().any(|(u, cmd)| {
                    u.slot >= 5 && matches!(cmd,
                        TurnCommand::UseSkill { target: t, .. }
                        | TurnCommand::BasicAttack { target: t } if *t == target)
                });
                hero_hits && pet_hits
            }
        });
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 5 (7 scenarios): DualControlSplitTarget
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexJishi,
            500 + v,
        );
        if v % 2 == 0 {
            // High-rage enemy Jishi ready to cast major artifact -> snipe with 锁魂镇岳铃!
            if let Some(ej) = eng.unit_mut(UnitRef {
                side: BattleSide::TeamB,
                slot: 3,
            }) {
                ej.rage = 135 + (v as u16 % 15);
            }
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop
            .joint_candidates
            .iter()
            .any(|c| c.combo_kind == Some(MacroComboKind::DualControlSplitTarget));
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 6 (7 scenarios): OpeningTempoDoubleBuff
    for v in 0..7u64 {
        let comps = [
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            TeamCompPreset::FlexXuanlei,
            TeamCompPreset::FlexJishi,
        ];
        let eng = build_guild_war_engine(
            &data,
            comps[(v as usize) % 4],
            comps[((v as usize) + 1) % 4],
            600 + v,
        );
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop
            .joint_candidates
            .iter()
            .any(|c| c.combo_kind == Some(MacroComboKind::OpeningTempoDoubleBuff));
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 7 (7 scenarios): AntiWardCounterBurst
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexXuanlei,
            TeamCompPreset::FlexJishi,
            700 + v,
        );
        for slot in 0..5u8 {
            if let Some(e) = eng.unit_mut(UnitRef {
                side: BattleSide::TeamB,
                slot,
            }) {
                if v % 2 == 0 {
                    apply_or_refresh_status(&mut e.statuses, "magic_dmg_reduce", 3, 40);
                } else {
                    e.shield = 1200 + (v as u32 * 100);
                }
            }
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop
            .joint_candidates
            .iter()
            .any(|c| c.combo_kind == Some(MacroComboKind::AntiWardCounterBurst));
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    // Family 8 (7 scenarios): EmergencyMassComeback (归墟造化葫 / 太清净露瓶 / 素雪澄心盏 + pre-cleanse!)
    for v in 0..7u64 {
        let mut eng = build_guild_war_engine(
            &data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            800 + v,
        );
        let jishi = UnitRef {
            side: BattleSide::TeamA,
            slot: 3,
        };
        if let Some(js) = eng.unit_mut(jishi) {
            js.rage = 150;
        }
        if v < 4 {
            // 3 dead heroes -> Jishi casts 归墟造化葫!
            for s in [0u8, 1, 2] {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: s,
                }) {
                    u.hp = 0;
                    u.alive = false;
                }
            }
        } else {
            // 3 sealed heroes -> Jishi casts 太清净露瓶 / 素雪澄心盏 (and even if Jishi is sealed, pet pre-cleanses!)
            for s in [0u8, 1, 2] {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: s,
                }) {
                    apply_or_refresh_status(&mut u.statuses, "seal_magic_and_shred", 2, 15);
                }
            }
            if v == 6 {
                if let Some(p) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: 5,
                }) {
                    p.stats.spd = 1350;
                }
                if let Some(js) = eng.unit_mut(jishi) {
                    apply_or_refresh_status(&mut js.statuses, "seal_artifact", 2, 0);
                }
            }
        }
        let prop = JointActionProposer::propose_team_candidates(&eng, &data, BattleSide::TeamA, &cfg);
        let hit = prop
            .joint_candidates
            .iter()
            .any(|c| c.combo_kind == Some(MacroComboKind::EmergencyMassComeback));
        total += 1;
        if hit {
            recalled += 1;
        }
    }

    assert_eq!(total, 56);
    let recall_pct = (recalled as f64 / total as f64) * 100.0;
    assert!(
        recall_pct >= 98.0,
        "combo recall across 56 crafted 10v10 tactical puzzles must be >= 98%, got {recalled}/{total} ({recall_pct:.2}%)"
    );
}
