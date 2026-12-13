use game_ai::{
    build_five_peaks_encounter, build_hexagram_sovereign_squad, build_star_mansion_squad,
    BattlePolicy, BossScriptPolicy, CombatProfile, DecisionBudget, DifficultyNpcPolicy,
    DifficultyTier, FallbackGuardedPolicy, HexagramEncounterKind, HexagramSovereignPolicy,
    PartialBattleView, PolicyFailure, StarMansionFormation, StarMansionPolicy, TeamPolicyOutput,
    UnitPolicyDecision, UtilityBattlePolicy,
};
use game_core::battle::{BattleEngine, BattleInitState};
use game_core::{compute_character_base_stats, generate_pet, BattleUnitInit, DeterministicRng};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

fn build_test_engine(data: &GameData, seed: u64) -> BattleEngine {
    let mut rng = DeterministicRng::new(seed);
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let pets = [
        "pet_yunling",
        "pet_cangyuan_chi",
        "pet_jiuwei_fox",
        "pet_xuanjia_turtle",
        "pet_moyu_golem",
    ];
    let mut units = Vec::new();
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for (slot, &cid) in classes.iter().enumerate() {
            let stats = compute_character_base_stats(data, cid).unwrap();
            let cls = data.class(cid).unwrap();
            let pet = generate_pet(data, (slot as u64 + 1) * 100, pets[slot], Grade::Yi, &mut rng)
                .unwrap();
            let mut u = BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                format!("{side:?}_{slot}"),
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_pet_roster(vec![pet]);
            u.initial_rage = 80;
            units.push(u);
        }
    }
    let init = BattleInitState::new(
        1,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).unwrap()
}

struct TimeoutPolicy;

impl BattlePolicy for TimeoutPolicy {
    fn policy_id(&self) -> &str {
        "simulated_timeout_backend"
    }

    fn try_decide_team_turn(
        &mut self,
        view: &PartialBattleView<'_>,
    ) -> Result<TeamPolicyOutput, PolicyFailure> {
        Err(PolicyFailure::Timeout {
            elapsed_ms: view.budget.max_duration_ms + 12,
            budget_ms: view.budget.max_duration_ms,
        })
    }

    fn decide_team_turn(&mut self, _view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        unreachable!("FallbackGuardedPolicy invokes try_decide_team_turn")
    }
}

struct SlowOverrunPolicy;

impl BattlePolicy for SlowOverrunPolicy {
    fn policy_id(&self) -> &str {
        "simulated_slow_wallclock_backend"
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        std::thread::sleep(std::time::Duration::from_millis(6));
        let mut util = UtilityBattlePolicy::legacy_guild_war();
        util.decide_team_turn(view)
    }
}

struct IllegalInjectorPolicy;

impl BattlePolicy for IllegalInjectorPolicy {
    fn policy_id(&self) -> &str {
        "simulated_illegal_command_backend"
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let allies = view.alive_ally_units();
        // Inject illegal skill + illegal summon + omit last ally to test full sanitizer coverage!
        let mut decisions = Vec::new();
        for (idx, &actor) in allies.iter().enumerate() {
            if idx == allies.len() - 1 {
                continue; // deliberately omit one alive ally
            }
            let cmd = if idx % 2 == 0 {
                TurnCommand::UseSkill {
                    skill_id: "nonexistent_forbidden_skill".into(),
                    target: actor,
                }
            } else {
                TurnCommand::SummonPet { loadout_slot: 99 }
            };
            decisions.push(UnitPolicyDecision {
                actor,
                command: cmd,
                score: 999.0,
                reason: "injected_illegal".into(),
                action_probs: Vec::new(),
            });
        }
        TeamPolicyOutput {
            policy_id: self.policy_id().into(),
            decisions,
            value_estimate: None,
            elapsed_us: 10,
            fallback_triggered: false,
            illegal_repairs: 0,
        }
    }
}

#[test]
fn all_existing_game_ai_controllers_adapt_cleanly_to_battle_policy_trait() {
    let data = GameData::load_embedded().unwrap();
    let engine = build_test_engine(&data, 2026_1201);
    let view = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(101),
    );

    // 1. UtilityBattlePolicy
    let mut util = UtilityBattlePolicy::calibrated_guild_war();
    let out_u = util.decide_team_turn(&view);
    assert_eq!(out_u.decisions.len(), 10);
    assert!(!out_u.fallback_triggered);
    assert!(out_u.value_estimate.is_some_and(|v| (0.0..=1.0).contains(&v)));
    for dec in &out_u.decisions {
        assert!(view.is_command_legal(dec.actor, &dec.command));
        assert!(!dec.action_probs.is_empty());
    }

    // 2. StarMansionPolicy
    let mut star_units = build_star_mansion_squad(
        &data,
        StarMansionFormation::AzureDragonControl,
        BattleSide::TeamB,
        77,
    );
    let mut player_units = build_star_mansion_squad(
        &data,
        StarMansionFormation::WhiteTigerBurst,
        BattleSide::TeamA,
        88,
    );
    player_units.append(&mut star_units);
    let star_eng = BattleEngine::new(
        BattleInitState::new(
            2,
            BattleContext::PveActivity {
                activity_id: "star_mansions".into(),
                stage: 1,
            },
            77,
            player_units,
        ),
        &data,
    )
    .unwrap();
    let star_view = PartialBattleView::new(
        &star_eng,
        &data,
        BattleSide::TeamB,
        DecisionBudget::realtime_npc(202),
    );
    let mut star_policy = StarMansionPolicy::new(StarMansionFormation::AzureDragonControl);
    let out_s = star_policy.decide_team_turn(&star_view);
    assert_eq!(out_s.decisions.len(), 10);
    for dec in &out_s.decisions {
        assert!(star_view.is_command_legal(dec.actor, &dec.command));
    }

    // 3. HexagramSovereignPolicy
    let mut hex_units = build_hexagram_sovereign_squad(
        &data,
        HexagramEncounterKind::QianHeaven,
        BattleSide::TeamB,
        99,
    );
    let mut opp_units = build_star_mansion_squad(
        &data,
        StarMansionFormation::BlackTortoiseCounter,
        BattleSide::TeamA,
        111,
    );
    opp_units.append(&mut hex_units);
    let hex_eng = BattleEngine::new(
        BattleInitState::new(
            3,
            BattleContext::PveActivity {
                activity_id: "hexagram_trials".into(),
                stage: 1,
            },
            99,
            opp_units,
        ),
        &data,
    )
    .unwrap();
    let hex_view = PartialBattleView::new(
        &hex_eng,
        &data,
        BattleSide::TeamB,
        DecisionBudget::realtime_npc(303),
    );
    let mut hex_policy = HexagramSovereignPolicy::new();
    let out_h = hex_policy.decide_team_turn(&hex_view);
    assert_eq!(out_h.decisions.len(), 10);
    for dec in &out_h.decisions {
        assert!(hex_view.is_command_legal(dec.actor, &dec.command));
    }

    // 4. BossScriptPolicy (Five Peaks encounter)
    let (mut boss_units, script) = build_five_peaks_encounter(&data, 1, BattleSide::TeamB, 123);
    let mut heroes = build_star_mansion_squad(
        &data,
        StarMansionFormation::WhiteTigerBurst,
        BattleSide::TeamA,
        456,
    );
    heroes.append(&mut boss_units);
    let boss_eng = BattleEngine::new(
        BattleInitState::new(
            4,
            BattleContext::PveActivity {
                activity_id: "five_peaks_purge".into(),
                stage: 1,
            },
            123,
            heroes,
        ),
        &data,
    )
    .unwrap();
    let boss_view = PartialBattleView::new(
        &boss_eng,
        &data,
        BattleSide::TeamB,
        DecisionBudget::realtime_npc(404),
    );
    let mut boss_policy = BossScriptPolicy::new(script);
    let out_b = boss_policy.decide_team_turn(&boss_view);
    assert!(!out_b.decisions.is_empty());
    for dec in &out_b.decisions {
        assert!(boss_view.is_command_legal(dec.actor, &dec.command));
    }
}

#[test]
fn fallback_guarded_policy_enforces_timeout_circuit_breaker_and_repairs_illegal_commands() {
    let data = GameData::load_embedded().unwrap();
    let engine = build_test_engine(&data, 2026_1202);
    let budget = DecisionBudget::realtime_npc(505).with_max_duration_ms(2);
    let view = PartialBattleView::new(&engine, &data, BattleSide::TeamA, budget);

    // 1. Explicit PolicyFailure::Timeout -> seamless calibrated utility fallback
    let mut guarded_timeout = FallbackGuardedPolicy::new(TimeoutPolicy);
    let out_t = guarded_timeout.decide_team_turn(&view);
    assert!(out_t.fallback_triggered);
    assert_eq!(out_t.decisions.len(), 10);
    for dec in &out_t.decisions {
        assert!(view.is_command_legal(dec.actor, &dec.command));
    }

    // 2. Wall-clock deadline overrun -> circuit breaker triggers fallback
    let mut guarded_slow = FallbackGuardedPolicy::new(SlowOverrunPolicy);
    let out_s = guarded_slow.decide_team_turn(&view);
    assert!(out_s.fallback_triggered);
    assert_eq!(out_s.decisions.len(), 10);
    for dec in &out_s.decisions {
        assert!(view.is_command_legal(dec.actor, &dec.command));
    }

    // 3. Illegal command injection + missing ally -> sanitizer repairs every single one!
    let generous_view = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(606).with_max_duration_ms(50),
    );
    let mut guarded_illegal = FallbackGuardedPolicy::new(IllegalInjectorPolicy);
    let out_i = guarded_illegal.decide_team_turn(&generous_view);
    assert!(!out_i.fallback_triggered);
    assert_eq!(out_i.decisions.len(), 10);
    assert_eq!(out_i.illegal_repairs, 10);
    for dec in &out_i.decisions {
        assert!(generous_view.is_command_legal(dec.actor, &dec.command));
    }
}

#[test]
fn all_five_difficulty_tiers_produce_valid_legal_decisions_and_never_peek_pending_commands() {
    let data = GameData::load_embedded().unwrap();
    let mut eng_clean = build_test_engine(&data, 2026_1203);
    let mut eng_with_hidden_opp_cmds = eng_clean.clone();

    // Submit hidden opponent commands onto TeamB in the second engine!
    for slot in 0..5u8 {
        let _ = eng_with_hidden_opp_cmds.submit_command(
            UnitRef {
                side: BattleSide::TeamB,
                slot,
            },
            TurnCommand::Defend,
        );
    }

    for tier in DifficultyTier::all() {
        let mut p1 = DifficultyNpcPolicy::new(tier);
        let mut p2 = DifficultyNpcPolicy::new(tier);
        let budget = DecisionBudget::realtime_npc(777)
            .with_max_duration_ms(tier.profile().default_budget_ms);

        let v1 = PartialBattleView::new(&eng_clean, &data, BattleSide::TeamA, budget);
        let v2 = PartialBattleView::new(
            &eng_with_hidden_opp_cmds,
            &data,
            BattleSide::TeamA,
            budget,
        );
        let o1 = p1.decide_team_turn(&v1);
        let o2 = p2.decide_team_turn(&v2);

        // Must be 100% bit-identical regardless of unrevealed opponent pending_commands!
        assert_eq!(o1.decisions.len(), 10);
        assert_eq!(o1.clone().into_commands(), o2.into_commands());
        for dec in &o1.decisions {
            assert!(v1.is_command_legal(dec.actor, &dec.command));
        }
    }
    let _ = (&mut eng_clean, CombatProfile::Balanced);
}
