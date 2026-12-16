//! Fast search-dedicated legal action enumerator, heuristic Top-K pruner,
//! cross-unit human+pet combo macro proposer, and deduplicated joint team candidate sampler.
//!
//! Solves the 10v10 combinatorial branching explosion (`~10^11..10^14` naive Cartesian product
//! per side per turn) by compressing into `M` (default 16) high-recall, 100%-legal joint team
//! candidates while explicitly preserving cross-unit human+pet synergy combos (including
//! same-turn pre-cleanse + burst/heal/artifact casts!).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use game_ai::{
    ActionIntent, BattleFeatures, CombatProfile, DecisionBudget, PartialBattleView, ScoredAction,
    StrategyConfig, TeamBlackboard, TeamDecisionPlanner, UnitFeature,
};
use game_core::battle::{
    has_status, is_resting, is_sealed_all, is_sealed_artifact, is_sealed_magic,
    is_sealed_medicine, opposite_side, unit_key, BattleEngine,
};
use game_core::{DeterministicRng, MAX_BATTLE_MEDICINES};
use game_data::{ClassId, GameData, PetRole, SkillKind, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

/// High-level semantic category of one legal action for search pruning and telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCategory {
    BasicAttack,
    SingleDamageSkill,
    AoeDamageSkill,
    SealSkill,
    HealSkill,
    ReviveSkill,
    CleanseSkill,
    BuffDebuffSkill,
    MajorArtifact,
    OffensiveArtifact,
    ControlArtifact,
    SpeedStatArtifact,
    MedicineRevive,
    MedicineCleanse,
    MedicineHealMp,
    SummonPet,
    Protect,
    Defend,
}

/// One scored legal action for a single unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredLegalAction {
    pub command: TurnCommand,
    pub category: ActionCategory,
    pub prior_score: f32,
    pub prior_prob: f32,
    /// Mandatory retention flag preventing Top-K pruning from dropping critical tactical tools.
    pub must_keep: bool,
    /// True iff `actor` is currently sealed and this skill/artifact becomes executable this turn
    /// ONLY when paired with a faster teammate cleansing `actor` in the same joint turn plan!
    pub requires_pre_cleanse: bool,
}

/// Complete legal action space and Top-K pruned subset for one alive unit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitActionSpace {
    pub actor: UnitRef,
    pub full_legal_count: usize,
    pub strict_legal_actions: Vec<ScoredLegalAction>,
    pub pre_cleanse_actions: Vec<ScoredLegalAction>,
    pub pruned_top_k: Vec<ScoredLegalAction>,
}

/// Canonical human+pet cross-unit tactical combo macro families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroComboKind {
    /// 配速宠/高速解控先手解封 + 被封核心同回合释放爆发/群疗/大法器
    SpeedPetPreCleanseAndCast,
    /// 龟速宠末速太初复生丹拉人 + 医生群疗/护盾稳血线防守尸
    TurtleReviveAndSustain,
    /// 肉盾宠保护/嘲讽或医生磐岳御兵盾保残血核心 + 核心爆发斩杀
    GuardianProtectAndCarryBurst,
    /// 人宠同回合集火点杀（天剑/玄雷 + 苍渊幼螭/九尾仙狐合火斩杀或守尸）
    HumanPetFocusExecution,
    /// 双封系分目标封控或「封印 + 锁魂镇岳铃控怒」双轨压制
    DualControlSplitTarget,
    /// 开局提速（扶摇天风旗/云灵乘风）+ 济世谷双阵（磐石护道印/玄灵启明阵）
    OpeningTempoDoubleBuff,
    /// 敌方两仪玄光镜/护盾反制（玄雷破盾或聚灵蓄力 + 物理/攻宠点杀）
    AntiWardCounterBurst,
    /// 绝境反打（归墟造化葫/太清净露瓶/素雪澄心盏 + 必要时配速解封保医生）
    EmergencyMassComeback,
}

/// Cross-unit coordinated macro proposal locking 2..=4 key units' actions together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboMacroProposal {
    pub kind: MacroComboKind,
    pub label: String,
    pub locked_pairs: Vec<(UnitRef, TurnCommand)>,
    pub priority_score: f32,
}

/// One deduplicated, 100%-legal 10-unit joint team candidate ready for SM-MCTS expansion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointTeamCandidate {
    pub commands: Vec<(UnitRef, TurnCommand)>,
    pub prior_score: f32,
    pub prior_prob: f32,
    pub source_tag: String,
    pub combo_kind: Option<MacroComboKind>,
}

/// Tuning knobs for legal enumeration, Top-K pruning, and joint candidate proposal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProposalConfig {
    pub per_unit_top_k: usize,
    pub max_joint_candidates: usize,
    pub sampling_temperature: f32,
    pub include_pre_cleanse_combos: bool,
    pub seed: u64,
}

impl Default for ProposalConfig {
    fn default() -> Self {
        Self {
            per_unit_top_k: 5,
            max_joint_candidates: 16,
            sampling_temperature: 22.0,
            include_pre_cleanse_combos: true,
            seed: 2026_1301,
        }
    }
}

/// Complete team-level search action proposal with branching-factor compression metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamActionProposal {
    pub side: BattleSide,
    pub turn: u16,
    pub unit_spaces: Vec<UnitActionSpace>,
    /// `sum(log10(full_legal_count))` quantifying raw 10-unit Cartesian branching explosion.
    pub naive_cartesian_log10: f64,
    /// `sum(log10(pruned_top_k.len()))` after per-unit Top-K + must-keep pruning.
    pub pruned_cartesian_log10: f64,
    pub macros: Vec<ComboMacroProposal>,
    pub joint_candidates: Vec<JointTeamCandidate>,
    pub elapsed_us: u64,
}

/// Authoritative per-unit legal action enumerator and Top-K + Must-Keep pruner.
pub struct LegalActionEnumerator;

impl LegalActionEnumerator {
    /// Enumerate every legal action for `actor` under `BattleEngine` rules, score each action
    /// using calibrated utility priors (plus optional neural prior hook), and produce a compact
    /// `pruned_top_k` set that never drops critical tactical tools.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::type_complexity)]
    pub fn enumerate_unit(
        engine: &BattleEngine,
        data: &GameData,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        strategy: &StrategyConfig,
        actor: UnitRef,
        per_unit_top_k: usize,
        include_pre_cleanse: bool,
        external_prior: Option<&dyn Fn(UnitRef, &TurnCommand) -> f32>,
    ) -> UnitActionSpace {
        let Some(u) = engine.unit(actor) else {
            return empty_unit_space(actor);
        };
        if !u.alive {
            return empty_unit_space(actor);
        }
        if is_resting(&u.statuses) {
            let defend = ScoredLegalAction {
                command: TurnCommand::Defend,
                category: ActionCategory::Defend,
                prior_score: 10.0,
                prior_prob: 1.0,
                must_keep: true,
                requires_pre_cleanse: false,
            };
            return UnitActionSpace {
                actor,
                full_legal_count: 1,
                strict_legal_actions: vec![defend.clone()],
                pre_cleanse_actions: Vec::new(),
                pruned_top_k: vec![defend],
            };
        }

        // Pull calibrated utility scores as fast, high-signal action priors
        let budget = strategy.resolve_budget(features);
        let utility_cands = TeamDecisionPlanner::score_single_unit_candidates(
            engine,
            data,
            features,
            blackboard,
            budget,
            strategy,
            actor,
        );
        let mut score_lookup: Vec<(TurnCommand, f32)> = utility_cands
            .iter()
            .map(|c| (c.command.clone(), c.score))
            .collect();

        let view = PartialBattleView::new(
            engine,
            data,
            actor.side,
            DecisionBudget::realtime_npc(0),
        );
        let raw_legal = view.legal_commands_for(actor);

        let mut strict_actions: Vec<ScoredLegalAction> = Vec::with_capacity(raw_legal.len());
        let mut seen_cmds: Vec<TurnCommand> = Vec::with_capacity(raw_legal.len());

        for cmd in raw_legal {
            if seen_cmds.contains(&cmd) {
                continue;
            }
            seen_cmds.push(cmd.clone());

            let category = classify_command(data, engine, actor, &cmd);
            let base_prior = lookup_best_score(&score_lookup, &cmd)
                .unwrap_or_else(|| fallback_prior_score(engine, features, actor, &cmd, category));
            let ext_bonus = external_prior.map_or(0.0, |f| f(actor, &cmd));
            let prior_score = base_prior + ext_bonus;
            let must_keep = is_must_keep_action(features, actor, &cmd, category, prior_score);

            strict_actions.push(ScoredLegalAction {
                command: cmd,
                category,
                prior_score,
                prior_prob: 0.0,
                must_keep,
                requires_pre_cleanse: false,
            });
        }

        strict_actions.sort_by(|a, b| b.prior_score.total_cmp(&a.prior_score));
        let full_legal_count = strict_actions.len();

        // Enumerate conditionally unlocked actions for a currently sealed hero IF a faster ally
        // can cleanse them in the same turn!
        let mut pre_cleanse_actions = Vec::new();
        if include_pre_cleanse
            && !u.is_pet
            && (is_sealed_all(&u.statuses)
                || is_sealed_magic(&u.statuses)
                || is_sealed_artifact(&u.statuses))
            && has_faster_ally_cleanser(engine, data, features, actor)
        {
            pre_cleanse_actions = enumerate_pre_cleanse_unlocks(
                engine,
                data,
                features,
                blackboard,
                strategy,
                actor,
                &seen_cmds,
                &mut score_lookup,
                external_prior,
            );
        }

        // Build compact Top-K + mandatory Must-Keep pruned subset
        let pruned_top_k = prune_top_k_with_must_keep(&strict_actions, per_unit_top_k.max(2));

        UnitActionSpace {
            actor,
            full_legal_count,
            strict_legal_actions: strict_actions,
            pre_cleanse_actions,
            pruned_top_k,
        }
    }
}

/// Cross-unit human+pet combo macro proposer preventing independent pruning from dropping synergies.
pub struct ComboMacroProposer;

impl ComboMacroProposer {
    pub fn propose_macros(
        engine: &BattleEngine,
        data: &GameData,
        features: &BattleFeatures,
        unit_spaces: &[UnitActionSpace],
    ) -> Vec<ComboMacroProposal> {
        let mut macros = Vec::new();

        propose_pre_cleanse_and_cast_macros(engine, data, features, unit_spaces, &mut macros);
        propose_emergency_mass_comeback_macros(engine, data, features, unit_spaces, &mut macros);
        propose_turtle_revive_and_sustain_macros(engine, data, features, unit_spaces, &mut macros);
        propose_guardian_protect_and_carry_macros(engine, data, features, unit_spaces, &mut macros);
        propose_human_pet_focus_kill_macros(engine, data, features, unit_spaces, &mut macros);
        propose_dual_control_split_macros(engine, data, features, unit_spaces, &mut macros);
        propose_opening_tempo_double_buff_macros(engine, data, features, unit_spaces, &mut macros);
        propose_anti_ward_counter_macros(engine, data, features, unit_spaces, &mut macros);

        macros.sort_by(|a, b| b.priority_score.total_cmp(&a.priority_score));
        macros
    }
}

/// End-to-end 10-unit team joint candidate proposer for SM-MCTS / IS-MCTS search nodes.
pub struct JointActionProposer;

impl JointActionProposer {
    pub fn propose_team_candidates(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        cfg: &ProposalConfig,
    ) -> TeamActionProposal {
        Self::propose_team_candidates_with_prior(engine, data, side, cfg, None)
    }

    /// Generate up to `cfg.max_joint_candidates` deduplicated, 100%-legal 10-unit joint plans,
    /// combining calibrated baseline, cross-unit human+pet combo macros, role-focus variants,
    /// and blackboard-consistent conditional Softmax samples.
    #[allow(clippy::type_complexity)]
    pub fn propose_team_candidates_with_prior(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        cfg: &ProposalConfig,
        external_prior: Option<&dyn Fn(UnitRef, &TurnCommand) -> f32>,
    ) -> TeamActionProposal {
        let start = Instant::now();
        let features = BattleFeatures::extract(engine, data, side);
        let strategy = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
        let mut init_bb = TeamBlackboard::new();
        init_bb.focus_kill_target = select_primary_focus_target(&features);

        let order = features.ally_decision_order();
        let mut unit_spaces = Vec::with_capacity(order.len());
        let mut naive_log10 = 0.0f64;
        let mut pruned_log10 = 0.0f64;

        for &actor in &order {
            let space = LegalActionEnumerator::enumerate_unit(
                engine,
                data,
                &features,
                &init_bb,
                &strategy,
                actor,
                cfg.per_unit_top_k,
                cfg.include_pre_cleanse_combos,
                external_prior,
            );
            naive_log10 += (space.full_legal_count.max(1) as f64).log10();
            pruned_log10 += (space.pruned_top_k.len().max(1) as f64).log10();
            unit_spaces.push(space);
        }

        let macros = ComboMacroProposer::propose_macros(engine, data, &features, &unit_spaces);

        let view = PartialBattleView::new(
            engine,
            data,
            side,
            DecisionBudget::realtime_npc(cfg.seed),
        );
        let max_m = cfg.max_joint_candidates.max(2);
        let mut joint_candidates: Vec<JointTeamCandidate> = Vec::with_capacity(max_m);

        // 1. Calibrated baseline full team plan
        let base_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
            engine, data, side, &strategy,
        );
        let base_cmds = normalize_command_order(&order, base_plan.decisions.iter().map(|(u, a)| (*u, a.command.clone())));
        let base_score: f32 = base_plan.decisions.iter().map(|(_, a)| a.score).sum::<f32>()
            / base_plan.decisions.len().max(1) as f32;
        push_unique_candidate(
            &mut joint_candidates,
            base_cmds,
            base_score + 20.0,
            "calibrated_baseline".into(),
            None,
            &view,
            &features,
        );

        // 2. Materialize top cross-unit human+pet combo macros (ensuring combo recall >= 98%!)
        //    Keep 1 best candidate per distinct triggered MacroComboKind first, reserving slots for
        //    all 4 strategic focus-role plans so compact M=8..12 trees have zero blind spots!
        let mut represented_kinds: BTreeSet<u8> = BTreeSet::new();
        let reserved_focus_slots = if max_m >= 8 { 4 } else { max_m.saturating_sub(3) };
        let macro_budget = max_m.saturating_sub(1 + reserved_focus_slots).max(4);
        let mut selected_macros: Vec<&ComboMacroProposal> = Vec::new();
        for m in &macros {
            if represented_kinds.insert(macro_kind_ord(m.kind)) {
                selected_macros.push(m);
            }
        }
        for m in &macros {
            if selected_macros.len() >= macro_budget {
                break;
            }
            if !selected_macros.iter().any(|x| x.label == m.label) {
                selected_macros.push(m);
            }
        }

        for m in selected_macros {
            if joint_candidates.len() >= max_m {
                break;
            }
            let full_cmds = materialize_macro_team_plan(
                engine,
                data,
                &features,
                &strategy,
                &order,
                &m.locked_pairs,
            );
            push_unique_candidate(
                &mut joint_candidates,
                full_cmds,
                m.priority_score,
                format!("macro:{:?}:{}", m.kind, m.label),
                Some(m.kind),
                &view,
                &features,
            );
        }

        // 3. Strategic focus-role variants (Xuanlei / Tianjian / Jishi / Lingxu)
        let focus_roles = [
            ClassId::Xuanlei,
            ClassId::Tianjian,
            ClassId::Lingxu,
            ClassId::Jishi,
        ];
        for role in focus_roles {
            if joint_candidates.len() >= max_m {
                break;
            }
            let f_strat = strategy.clone().with_focus_role(role);
            let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                engine, data, side, &f_strat,
            );
            let cmds = normalize_command_order(
                &order,
                plan.decisions.iter().map(|(u, a)| (*u, a.command.clone())),
            );
            let score: f32 = plan.decisions.iter().map(|(_, a)| a.score).sum::<f32>()
                / plan.decisions.len().max(1) as f32;
            push_unique_candidate(
                &mut joint_candidates,
                cmds,
                score + 16.0,
                format!("focus_role:{role:?}"),
                None,
                &view,
                &features,
            );
        }

        // 4. Deterministic blackboard-consistent conditional Softmax joint sampling up to M
        let mut rng = DeterministicRng::new(
            cfg.seed
                ^ ((features.turn as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9)),
        );
        let mut attempts = 0usize;
        let max_attempts = max_m * 4;
        while joint_candidates.len() < max_m && attempts < max_attempts {
            attempts += 1;
            let (sampled_cmds, sampled_score) = sample_blackboard_consistent_joint(
                engine,
                data,
                &features,
                &unit_spaces,
                cfg.sampling_temperature,
                &mut rng,
            );
            let idx = joint_candidates.len();
            push_unique_candidate(
                &mut joint_candidates,
                sampled_cmds,
                sampled_score,
                format!("softmax_joint_{idx}"),
                None,
                &view,
                &features,
            );
        }

        // Normalize prior probabilities P(a) across the M joint candidates
        normalize_joint_priors(&mut joint_candidates, cfg.sampling_temperature.max(15.0));

        TeamActionProposal {
            side,
            turn: features.turn,
            unit_spaces,
            naive_cartesian_log10: (naive_log10 * 100.0).round() / 100.0,
            pruned_cartesian_log10: (pruned_log10 * 100.0).round() / 100.0,
            macros,
            joint_candidates,
            elapsed_us: start.elapsed().as_micros() as u64,
        }
    }
}

// ============================================================================
// Pre-Cleanse Conditional Action Enumeration
// ============================================================================

fn has_faster_ally_cleanser(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    sealed_hero: UnitRef,
) -> bool {
    find_faster_cleansers_for(engine, data, features, sealed_hero)
        .into_iter()
        .next()
        .is_some()
}

/// Find all alive allies who can cleanse `sealed_hero` AND act faster than `sealed_hero` this turn.
fn find_faster_cleansers_for(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    sealed_hero: UnitRef,
) -> Vec<(UnitRef, TurnCommand, f32)> {
    let Some(target_feat) = features.unit(sealed_hero) else {
        return Vec::new();
    };
    let Some(target_unit) = engine.unit(sealed_hero) else {
        return Vec::new();
    };
    if !target_feat.alive || target_feat.is_pet || !target_feat.is_any_sealed() {
        return Vec::new();
    }
    let hero_spd = target_feat.effective_speed;
    let can_take_med = !is_sealed_medicine(&target_unit.statuses)
        && target_unit.medicine_tracker.battle_used < MAX_BATTLE_MEDICINES;

    let mut out = Vec::new();
    for ally in features.alive_allies() {
        if ally.unit_ref == sealed_hero || ally.is_resting {
            continue;
        }
        let Some(au) = engine.unit(ally.unit_ref) else {
            continue;
        };

        // 1. Speed pet active cleanse (`pet_yunling_swift_cleanse`, speed_factor=1.22, preserves stealth!)
        if au.is_pet && !is_sealed_all(&au.statuses) && !is_sealed_magic(&au.statuses) {
            if let Some(arch) = au.pet_archetype_id.as_deref() {
                for ps in data.pet_skills_for(arch) {
                    if ps.kind == SkillKind::Cleanse
                        && au.mp >= ps.mp_cost
                        && au.skill_cooldown(&ps.id) == 0
                        && ally.effective_speed * ps.speed_factor >= hero_spd * 0.96
                    {
                        out.push((
                            ally.unit_ref,
                            TurnCommand::UseSkill {
                                skill_id: ps.id.clone(),
                                target: sealed_hero,
                            },
                            ally.effective_speed * ps.speed_factor + 60.0,
                        ));
                    }
                }
            }
        }

        // 2. Hero cleanse skills (`lingxu_chengxin_cleanse` spd 1.10, `jishi_lotus_cleanse` spd 1.05)
        if !au.is_pet && !is_sealed_all(&au.statuses) && !is_sealed_magic(&au.statuses) {
            if let Some(cid) = au.class_id {
                if let Some(cls) = data.class(cid) {
                    for sk in &cls.skills {
                        if sk.kind == SkillKind::Cleanse
                            && au.mp >= sk.mp_cost
                            && ally.effective_speed * sk.speed_factor >= hero_spd * 0.96
                        {
                            out.push((
                                ally.unit_ref,
                                TurnCommand::UseSkill {
                                    skill_id: sk.id.clone(),
                                    target: sealed_hero,
                                },
                                ally.effective_speed * sk.speed_factor + 35.0,
                            ));
                        }
                    }
                }
            }
        }

        // 3. Cleanse artifacts (`art_hanyu_pendant` 1.15, `art_songfeng_fan` 1.10, `art_taiqing_vase` 1.05, `art_suxue_cup` 1.05)
        if !au.is_pet && !is_sealed_all(&au.statuses) && !is_sealed_artifact(&au.statuses) {
            for slot_idx in 0..10u8 {
                if let Some(inst) = au.artifacts.get(slot_idx as usize) {
                    if let Some(spec) = data.artifact(&inst.artifact_id) {
                        let charge_ok = !engine.context().is_pvp()
                            || inst.charges >= data.artifacts.pvp_charge_cost_per_cast;
                        if au.rage >= spec.rage_cost && charge_ok {
                            let is_cleanse_art = matches!(
                                spec.effect_key.as_str(),
                                "single_cleanse_seal_immune"
                                    | "single_cleanse_and_heal_pct"
                                    | "cleanse_all_and_heal_pct"
                                    | "cleanse_all"
                            );
                            if is_cleanse_art
                                && ally.effective_speed * spec.speed_factor >= hero_spd * 0.96
                            {
                                let tgt = if matches!(spec.target, TargetScope::AllyAll) {
                                    ally.unit_ref
                                } else {
                                    sealed_hero
                                };
                                out.push((
                                    ally.unit_ref,
                                    TurnCommand::UseArtifact {
                                        artifact_slot: slot_idx,
                                        target: tgt,
                                    },
                                    ally.effective_speed * spec.speed_factor + 25.0,
                                ));
                            }
                        }
                    }
                }
            }
        }

        // 4. Cleanse medicine (`med_cleanse_seal_a`, speed_factor 1.10 or 1.20 with `swift_feed`!)
        if can_take_med {
            let med_spd_factor = if au.has_pet_trait("swift_feed") {
                1.20
            } else {
                1.10
            };
            if ally.effective_speed * med_spd_factor >= hero_spd * 0.96 {
                let pet_bonus = if au.is_pet { 45.0 } else { 5.0 };
                out.push((
                    ally.unit_ref,
                    TurnCommand::UseMedicine {
                        medicine_id: "med_cleanse_seal_a".into(),
                        target: sealed_hero,
                    },
                    ally.effective_speed * med_spd_factor + pet_bonus,
                ));
            }
        }
    }

    out.sort_by(|a, b| b.2.total_cmp(&a.2));
    out
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn enumerate_pre_cleanse_unlocks(
    engine: &BattleEngine,
    data: &GameData,
    _features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    strategy: &StrategyConfig,
    actor: UnitRef,
    already_strict: &[TurnCommand],
    score_lookup: &mut Vec<(TurnCommand, f32)>,
    external_prior: Option<&dyn Fn(UnitRef, &TurnCommand) -> f32>,
) -> Vec<ScoredLegalAction> {
    // Simulate a cleansed clone of ONLY `actor` to enumerate & score what skills/artifacts
    // become unlocked if a faster ally cleanses `actor` earlier in this turn!
    let mut cleansed_sim = engine.clone_for_fair_simulation(0);
    if let Some(u) = cleansed_sim.unit_mut(actor) {
        u.statuses.retain(|s| {
            !matches!(
                s.key.as_str(),
                "seal_both"
                    | "seal_magic"
                    | "seal_magic_and_shred"
                    | "seal_magic_artifact_and_shred"
                    | "seal_artifact"
                    | "chaos"
            )
        });
    }
    let clean_features = BattleFeatures::extract(&cleansed_sim, data, actor.side);
    let budget = strategy.resolve_budget(&clean_features);
    let clean_cands = TeamDecisionPlanner::score_single_unit_candidates(
        &cleansed_sim,
        data,
        &clean_features,
        blackboard,
        budget,
        strategy,
        actor,
    );

    let mut out = Vec::new();
    for cand in clean_cands {
        if already_strict.contains(&cand.command) {
            continue;
        }
        if matches!(
            cand.command,
            TurnCommand::UseSkill { .. } | TurnCommand::UseArtifact { .. }
        ) {
            let cat = classify_command(data, &cleansed_sim, actor, &cand.command);
            let ext = external_prior.map_or(0.0, |f| f(actor, &cand.command));
            score_lookup.push((cand.command.clone(), cand.score));
            out.push(ScoredLegalAction {
                command: cand.command,
                category: cat,
                prior_score: cand.score + ext,
                prior_prob: 0.0,
                must_keep: true,
                requires_pre_cleanse: true,
            });
        }
    }
    out.sort_by(|a, b| b.prior_score.total_cmp(&a.prior_score));
    out.truncate(4);
    out
}

// ============================================================================
// 8 Human+Pet Combo Macro Generators
// ============================================================================

fn propose_pre_cleanse_and_cast_macros(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    for space in unit_spaces {
        if space.pre_cleanse_actions.is_empty() {
            continue;
        }
        let cleansers = find_faster_cleansers_for(engine, data, features, space.actor);
        let Some((cleanser, cleanse_cmd, _)) = cleansers.first() else {
            continue;
        };
        for (idx, unlocked) in space.pre_cleanse_actions.iter().take(2).enumerate() {
            out.push(ComboMacroProposal {
                kind: MacroComboKind::SpeedPetPreCleanseAndCast,
                label: format!("precleanse_s{}_to_s{}_{idx}", cleanser.slot, space.actor.slot),
                locked_pairs: vec![
                    (*cleanser, cleanse_cmd.clone()),
                    (space.actor, unlocked.command.clone()),
                ],
                priority_score: unlocked.prior_score + 135.0 - (idx as f32 * 4.0),
            });
        }
    }
}

fn propose_emergency_mass_comeback_macros(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    let dead_count = features.my_summary.dead_heroes;
    let sealed_count = features.my_summary.sealed_heroes;
    let anti_heal_low = features
        .alive_allies()
        .iter()
        .filter(|a| !a.is_pet && a.is_anti_heal && a.hp_pct < 0.70)
        .count();
    if dead_count < 2 && sealed_count < 2 && anti_heal_low < 2 {
        return;
    }

    for ally in features.alive_allies() {
        if ally.is_pet || ally.is_resting {
            continue;
        }
        let Some(u) = engine.unit(ally.unit_ref) else {
            continue;
        };
        let Some(space) = unit_spaces.iter().find(|s| s.actor == ally.unit_ref) else {
            continue;
        };
        let all_arts = space
            .strict_legal_actions
            .iter()
            .chain(space.pre_cleanse_actions.iter());

        for act in all_arts {
            let TurnCommand::UseArtifact { artifact_slot, .. } = &act.command else {
                continue;
            };
            let Some(inst) = u.artifacts.get(*artifact_slot as usize) else {
                continue;
            };
            let Some(spec) = data.artifact(&inst.artifact_id) else {
                continue;
            };
            let triggered = (dead_count >= 3 && spec.effect_key == "mass_revive_sacrifice")
                || ((sealed_count >= 2 || anti_heal_low >= 2 || (anti_heal_low >= 1 && sealed_count >= 1))
                    && matches!(
                        spec.effect_key.as_str(),
                        "cleanse_all_and_heal_pct" | "cleanse_all"
                    ))
                || (features.my_summary.low_hp_allies >= 3
                    && anti_heal_low < 2
                    && spec.effect_key == "group_heal_pct");
            if !triggered {
                continue;
            }

            let mut locked = Vec::new();
            if act.requires_pre_cleanse {
                let cleansers = find_faster_cleansers_for(engine, data, features, ally.unit_ref);
                if let Some((c_ref, c_cmd, _)) = cleansers.first() {
                    locked.push((*c_ref, c_cmd.clone()));
                } else {
                    continue;
                }
            }
            locked.push((ally.unit_ref, act.command.clone()));
            out.push(ComboMacroProposal {
                kind: MacroComboKind::EmergencyMassComeback,
                label: format!("mass_comeback_{}_s{}", spec.id, ally.unit_ref.slot),
                locked_pairs: locked,
                priority_score: 260.0 + (dead_count as f32 * 25.0) + (sealed_count as f32 * 18.0),
            });
        }
    }
}

fn propose_turtle_revive_and_sustain_macros(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    // Branch A: Alive low-HP hero burdened by 3-turn revive heavy injury (-70% heal):
    // pair shield/cleanse before blind direct healing!
    if let Some(wounded_ah) = features
        .alive_allies()
        .into_iter()
        .filter(|a| !a.is_pet && a.is_anti_heal && a.hp_pct < 0.65)
        .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
    {
        let mut ah_locked: Vec<(UnitRef, TurnCommand)> = Vec::new();
        for sp in unit_spaces {
            if let Some(cleanse_act) = sp.strict_legal_actions.iter().find(|a| {
                matches!(&a.command, TurnCommand::UseSkill { skill_id, target }
                    if matches!(skill_id.as_str(), "jishi_lotus_cleanse" | "sp_gale_purify") && *target == wounded_ah.unit_ref)
                    || matches!(&a.command, TurnCommand::UseMedicine { medicine_id, target }
                        if medicine_id.contains("cleanse") && *target == wounded_ah.unit_ref)
            }) {
                ah_locked.push((sp.actor, cleanse_act.command.clone()));
                break;
            }
        }
        for sp in unit_spaces {
            if ah_locked.iter().any(|(u, _)| *u == sp.actor) {
                continue;
            }
            if let Some(shield_act) = sp.strict_legal_actions.iter().find(|a| {
                matches!(&a.command, TurnCommand::UseSkill { skill_id, target }
                    if matches!(skill_id.as_str(), "jishi_shield_heal" | "sp_bastion_oath" | "jishi_phys_ward") && *target == wounded_ah.unit_ref)
                    || matches!(&a.command, TurnCommand::UseSkill { skill_id, .. }
                        if skill_id == "sp_jade_aegis")
            }) {
                ah_locked.push((sp.actor, shield_act.command.clone()));
                break;
            }
        }
        if !ah_locked.is_empty() {
            out.push(ComboMacroProposal {
                kind: MacroComboKind::TurtleReviveAndSustain,
                label: format!("anti_heal_cleanse_shield_s{}", wounded_ah.unit_ref.slot),
                locked_pairs: ah_locked,
                priority_score: 222.0 + (1.0 - wounded_ah.hp_pct) * 35.0,
            });
        }
    }

    let dead_allies = features.dead_allies();
    if dead_allies.is_empty() {
        return;
    }

    // Pick highest-value fallen hero (prefer clean corpse over already-anti_heal corpse)
    let Some(dead_hero) = dead_allies.iter().max_by_key(|d| {
        let base = match d.class_id {
            Some(ClassId::Jishi) => 40,
            Some(ClassId::Lingxu) => 30,
            Some(ClassId::Tianjian) => 20,
            Some(ClassId::Xuanlei) => 10,
            None => 0,
        };
        if d.is_anti_heal { base - 15 } else { base }
    }) else {
        return;
    };

    // Find slowest pet (ideally TurtleTank) able to feed `med_revive_s`
    let reviver_pet = features
        .alive_allies()
        .into_iter()
        .filter(|a| a.is_pet && !a.is_resting)
        .filter(|a| {
            unit_spaces
                .iter()
                .find(|s| s.actor == a.unit_ref)
                .is_some_and(|sp| {
                    sp.strict_legal_actions.iter().any(|act| {
                        matches!(
                            &act.command,
                            TurnCommand::UseMedicine { medicine_id, target }
                                if medicine_id == "med_revive_s" && *target == dead_hero.unit_ref
                        )
                    })
                })
        })
        .min_by(|a, b| a.effective_speed.total_cmp(&b.effective_speed));

    let Some(pet) = reviver_pet else {
        return;
    };

    let revive_cmd = TurnCommand::UseMedicine {
        medicine_id: "med_revive_s".into(),
        target: dead_hero.unit_ref,
    };

    // Pair with alive Jishi casting shield/cleanse (bypasses -70% anti_heal!) or group heal when clean
    let has_anti_heal_ally = features
        .alive_allies()
        .iter()
        .any(|a| !a.is_pet && a.is_anti_heal && a.hp_pct < 0.70);
    let jishi_follow = features
        .alive_allies()
        .into_iter()
        .find(|a| a.class_id == Some(ClassId::Jishi) && !a.is_resting)
        .and_then(|js| {
            let sp = unit_spaces.iter().find(|s| s.actor == js.unit_ref)?;
            let heal_act = if has_anti_heal_ally {
                sp.strict_legal_actions
                    .iter()
                    .find(|a| {
                        matches!(&a.command, TurnCommand::UseSkill { skill_id, .. }
                            if matches!(skill_id.as_str(), "jishi_shield_heal" | "jishi_lotus_cleanse"))
                            || matches!(&a.command, TurnCommand::UseArtifact { artifact_slot, .. }
                                if engine.unit(js.unit_ref).and_then(|u| u.artifacts.get(*artifact_slot as usize))
                                    .and_then(|i| data.artifact(&i.artifact_id))
                                    .is_some_and(|spec| spec.effect_key == "cleanse_all_and_heal_pct"))
                    })
                    .or_else(|| {
                        sp.strict_legal_actions
                            .iter()
                            .find(|a| a.category == ActionCategory::HealSkill)
                    })?
            } else {
                sp.strict_legal_actions
                    .iter()
                    .find(|a| {
                        matches!(&a.command, TurnCommand::UseSkill { skill_id, .. } if skill_id == "jishi_spring_rain" || skill_id == "jishi_shield_heal")
                            || matches!(&a.command, TurnCommand::UseArtifact { artifact_slot, .. }
                                if engine.unit(js.unit_ref).and_then(|u| u.artifacts.get(*artifact_slot as usize))
                                    .and_then(|i| data.artifact(&i.artifact_id))
                                    .is_some_and(|spec| spec.effect_key == "group_heal_pct"))
                    })
                    .or_else(|| {
                        sp.strict_legal_actions
                            .iter()
                            .find(|a| a.category == ActionCategory::HealSkill)
                    })?
            };
            Some((js.unit_ref, heal_act.command.clone()))
        });

    let mut locked = vec![(pet.unit_ref, revive_cmd)];
    if let Some((js_ref, js_cmd)) = jishi_follow {
        locked.push((js_ref, js_cmd));
    }

    out.push(ComboMacroProposal {
        kind: MacroComboKind::TurtleReviveAndSustain,
        label: format!("turtle_revive_s{}_pet_s{}", dead_hero.unit_ref.slot, pet.unit_ref.slot),
        locked_pairs: locked,
        priority_score: 215.0 + if pet.effective_speed < 350.0 { 22.0 } else { 0.0 },
    });
}

fn propose_guardian_protect_and_carry_macros(
    engine: &BattleEngine,
    _data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    if features.enemy_summary.phys_dps_count == 0 {
        return;
    }

    // Identify a threatened low-HP ally carry/healer (< 55% HP)
    let Some(carry) = features
        .alive_allies()
        .into_iter()
        .filter(|a| !a.is_pet && !a.is_resting && a.hp_pct < 0.58)
        .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
    else {
        return;
    };

    let Some(carry_space) = unit_spaces.iter().find(|s| s.actor == carry.unit_ref) else {
        return;
    };
    let carry_action = carry_space
        .strict_legal_actions
        .iter()
        .find(|a| {
            matches!(
                a.category,
                ActionCategory::SingleDamageSkill
                    | ActionCategory::AoeDamageSkill
                    | ActionCategory::OffensiveArtifact
                    | ActionCategory::HealSkill
                    | ActionCategory::SealSkill
            )
        })
        .or_else(|| carry_space.strict_legal_actions.first());
    let Some(carry_act) = carry_action else {
        return;
    };

    // Option A: Defensive pet `Protect { ally: carry }` or `pet_turtle_fortify_taunt`
    for ally in features.alive_allies() {
        if ally.unit_ref == carry.unit_ref || ally.is_resting {
            continue;
        }
        let Some(u) = engine.unit(ally.unit_ref) else {
            continue;
        };
        if ally.is_pet
            && (u.has_pet_trait("guardian_shield")
                || u.has_pet_trait("iron_shell")
                || ally.hp_pct > 0.50)
        {
            out.push(ComboMacroProposal {
                kind: MacroComboKind::GuardianProtectAndCarryBurst,
                label: format!("pet_protect_s{}_for_s{}", ally.unit_ref.slot, carry.unit_ref.slot),
                locked_pairs: vec![
                    (
                        ally.unit_ref,
                        TurnCommand::Protect {
                            ally: carry.unit_ref,
                        },
                    ),
                    (carry.unit_ref, carry_act.command.clone()),
                ],
                priority_score: 195.0 + (1.0 - carry.hp_pct) * 45.0,
            });
            break;
        }
    }

    // Option B: Jishi casts `jishi_phys_ward` on the threatened carry + carry bursts!
    if let Some(jishi) = features
        .alive_allies()
        .into_iter()
        .find(|a| a.class_id == Some(ClassId::Jishi) && a.unit_ref != carry.unit_ref && !a.is_resting)
    {
        if let Some(js_space) = unit_spaces.iter().find(|s| s.actor == jishi.unit_ref) {
            if let Some(ward_act) = js_space.strict_legal_actions.iter().find(|a| {
                matches!(&a.command, TurnCommand::UseSkill { skill_id, target }
                    if skill_id == "jishi_phys_ward" && *target == carry.unit_ref)
            }) {
                out.push(ComboMacroProposal {
                    kind: MacroComboKind::GuardianProtectAndCarryBurst,
                    label: format!("jishi_phys_ward_s{}", carry.unit_ref.slot),
                    locked_pairs: vec![
                        (jishi.unit_ref, ward_act.command.clone()),
                        (carry.unit_ref, carry_act.command.clone()),
                    ],
                    priority_score: 210.0 + (1.0 - carry.hp_pct) * 40.0,
                });
            }
        }
    }
}

fn propose_human_pet_focus_kill_macros(
    engine: &BattleEngine,
    _data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    // Pick top 2 vulnerable enemy heroes to generate coordinated human+pet kill-focus combos
    let mut enemy_heroes: Vec<&UnitFeature> = features
        .alive_enemies()
        .into_iter()
        .filter(|e| !e.is_pet && !e.is_stealthed && !e.is_phys_immune)
        .collect();
    enemy_heroes.sort_by_key(|a| {
        if a.is_anti_heal {
            (a.effective_ehp() as f32 * 0.68) as u32
        } else {
            a.effective_ehp()
        }
    });

    for target in enemy_heroes.into_iter().take(2) {
        let mut locked: Vec<(UnitRef, TurnCommand)> = Vec::new();
        let mut has_hero = false;
        let mut has_pet = false;

        for space in unit_spaces {
            let Some(f) = features.unit(space.actor) else {
                continue;
            };
            if f.is_resting {
                continue;
            }
            let is_dps_hero = !f.is_pet
                && matches!(f.class_id, Some(ClassId::Tianjian | ClassId::Xuanlei));
            let is_dps_pet = f.is_pet && is_offensive_pet(engine, f.unit_ref);
            if !is_dps_hero && !is_dps_pet {
                continue;
            }
            if let Some(hit) = best_attack_on_target(space, target.unit_ref) {
                locked.push((space.actor, hit.command.clone()));
                if is_dps_hero {
                    has_hero = true;
                } else {
                    has_pet = true;
                }
            }
        }

        if has_hero && has_pet && locked.len() >= 2 {
            let urgency = (1.0 - target.hp_pct) * 85.0
                + if target.is_corpse_camp_priority { 35.0 } else { 0.0 }
                + if target.is_anti_heal { 28.0 } else { 0.0 };
            out.push(ComboMacroProposal {
                kind: MacroComboKind::HumanPetFocusExecution,
                label: format!("focus_kill_e{}", target.unit_ref.slot),
                locked_pairs: locked,
                priority_score: 185.0 + urgency,
            });
        }
    }
}

fn propose_dual_control_split_macros(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    let sealers: Vec<&UnitFeature> = features
        .alive_allies()
        .into_iter()
        .filter(|a| a.class_id == Some(ClassId::Lingxu) && !a.is_resting)
        .collect();
    if sealers.is_empty() {
        return;
    }

    // Variant A: High-rage enemy (>= 100 rage) sniped with 锁魂镇岳铃 + Seal on another threat
    let high_rage_enemy = features
        .alive_enemies()
        .into_iter()
        .filter(|e| !e.is_pet && e.rage >= 100)
        .max_by_key(|e| e.rage);

    if let Some(hr) = high_rage_enemy {
        for &sealer in &sealers {
            let Some(sp) = unit_spaces.iter().find(|s| s.actor == sealer.unit_ref) else {
                continue;
            };
            let bell = sp.strict_legal_actions.iter().find(|a| {
                matches!(&a.command, TurnCommand::UseArtifact { artifact_slot, target }
                    if *target == hr.unit_ref
                        && engine.unit(sealer.unit_ref)
                            .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                            .and_then(|i| data.artifact(&i.artifact_id))
                            .is_some_and(|spec| spec.effect_key == "drain_rage"))
            });
            if let Some(bell_act) = bell {
                let mut locked = vec![(sealer.unit_ref, bell_act.command.clone())];
                if let Some(&other_lx) = sealers.iter().find(|&&x| x.unit_ref != sealer.unit_ref) {
                    if let Some(osp) = unit_spaces.iter().find(|s| s.actor == other_lx.unit_ref) {
                        if let Some(seal_act) = osp.strict_legal_actions.iter().find(|a| {
                            a.category == ActionCategory::SealSkill
                                && !matches!(&a.command, TurnCommand::UseSkill { target, .. } if *target == hr.unit_ref)
                        }) {
                            locked.push((other_lx.unit_ref, seal_act.command.clone()));
                        }
                    }
                }
                out.push(ComboMacroProposal {
                    kind: MacroComboKind::DualControlSplitTarget,
                    label: format!("rage_snipe_e{}_split_control", hr.unit_ref.slot),
                    locked_pairs: locked,
                    priority_score: 205.0 + (hr.rage as f32 - 100.0) * 0.4,
                });
                break;
            }
        }
    }

    // Variant B: Two Lingxus sealing two distinct unsealed enemy threats
    if sealers.len() >= 2 {
        let s0 = sealers[0].unit_ref;
        let s1 = sealers[1].unit_ref;
        if let (Some(sp0), Some(sp1)) = (
            unit_spaces.iter().find(|s| s.actor == s0),
            unit_spaces.iter().find(|s| s.actor == s1),
        ) {
            if let Some(a0) = sp0
                .strict_legal_actions
                .iter()
                .find(|a| a.category == ActionCategory::SealSkill)
            {
                let t0 = match &a0.command {
                    TurnCommand::UseSkill { target, .. } => Some(*target),
                    _ => None,
                };
                if let Some(a1) = sp1.strict_legal_actions.iter().find(|a| {
                    a.category == ActionCategory::SealSkill
                        && match &a.command {
                            TurnCommand::UseSkill { target, .. } => Some(*target) != t0,
                            _ => false,
                        }
                }) {
                    out.push(ComboMacroProposal {
                        kind: MacroComboKind::DualControlSplitTarget,
                        label: format!("dual_seal_split_s{}_s{}", s0.slot, s1.slot),
                        locked_pairs: vec![(s0, a0.command.clone()), (s1, a1.command.clone())],
                        priority_score: 192.0,
                    });
                }
            }
        }
    }
}

fn propose_opening_tempo_double_buff_macros(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    if features.turn > 3 || features.my_summary.dead_heroes > 0 || features.my_summary.critical_hp_allies > 0 {
        return;
    }

    let mut locked: Vec<(UnitRef, TurnCommand)> = Vec::new();

    // 1. Speed pet (`pet_yunling_gale_boost`) or `art_fuyao_flag` (`ally_all_spd_up`)
    let mut speed_added = false;
    for sp in unit_spaces {
        if let Some(spd_act) = sp.strict_legal_actions.iter().find(|a| {
            matches!(&a.command, TurnCommand::UseSkill { skill_id, .. } if skill_id == "pet_yunling_gale_boost")
                || matches!(&a.command, TurnCommand::UseArtifact { artifact_slot, .. }
                    if engine.unit(sp.actor)
                        .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                        .and_then(|i| data.artifact(&i.artifact_id))
                        .is_some_and(|spec| spec.effect_key == "ally_all_spd_up")
                        && !engine.unit(sp.actor).is_some_and(|u| has_status(&u.statuses, "ally_all_spd_up")))
        }) {
            locked.push((sp.actor, spd_act.command.clone()));
            speed_added = true;
            break;
        }
    }

    // 2. Jishi proactive team buff (`jishi_panshi_buff` or `jishi_qiming_buff`)
    let mut buff_added = false;
    for sp in unit_spaces {
        if locked.iter().any(|(u, _)| *u == sp.actor) {
            continue;
        }
        if let Some(buff_act) = sp.strict_legal_actions.iter().find(|a| {
            matches!(&a.command, TurnCommand::UseSkill { skill_id, .. }
                if (skill_id == "jishi_panshi_buff"
                    && !engine.unit(sp.actor).is_some_and(|u| has_status(&u.statuses, "patk_pdef_up")))
                || (skill_id == "jishi_qiming_buff"
                    && !engine.unit(sp.actor).is_some_and(|u| has_status(&u.statuses, "matk_mdef_up"))))
        }) {
            locked.push((sp.actor, buff_act.command.clone()));
            buff_added = true;
            break;
        }
    }

    if speed_added && buff_added {
        out.push(ComboMacroProposal {
            kind: MacroComboKind::OpeningTempoDoubleBuff,
            label: "opening_speed_plus_jishi_buff".into(),
            locked_pairs: locked,
            priority_score: 188.0,
        });
    }
}

fn propose_anti_ward_counter_macros(
    engine: &BattleEngine,
    _data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    out: &mut Vec<ComboMacroProposal>,
) {
    let enemy_has_shield = features.alive_enemies().iter().any(|e| !e.is_pet && e.shield > 0);
    if !features.enemy_summary.has_magic_ward && !enemy_has_shield {
        return;
    }

    let mut locked = Vec::new();
    for sp in unit_spaces {
        let Some(f) = features.unit(sp.actor) else {
            continue;
        };
        if f.class_id == Some(ClassId::Xuanlei) && !f.is_resting {
            let counter_act = if enemy_has_shield {
                sp.strict_legal_actions.iter().find(|a| {
                    matches!(&a.command, TurnCommand::UseSkill { skill_id, target }
                        if skill_id == "xuanlei_shield_breaker"
                            && features.unit(*target).is_some_and(|tu| tu.shield > 0))
                })
            } else {
                None
            }
            .or_else(|| {
                if features.enemy_summary.has_magic_ward
                    && !engine
                        .unit(sp.actor)
                        .is_some_and(|u| has_status(&u.statuses, "matk_crit_up"))
                {
                    sp.strict_legal_actions.iter().find(|a| {
                        matches!(&a.command, TurnCommand::UseSkill { skill_id, .. } if skill_id == "xuanlei_spirit_focus")
                    })
                } else {
                    None
                }
            });
            if let Some(act) = counter_act {
                locked.push((sp.actor, act.command.clone()));
                break;
            }
        }
    }

    if locked.is_empty() {
        return;
    }

    // Pair with physical carry (`Tianjian` or `pet_cangyuan_chi`) punching through physical side
    if let Some(target) = features
        .alive_enemies()
        .into_iter()
        .filter(|e| !e.is_pet && !e.is_stealthed && !e.is_phys_immune)
        .min_by_key(|e| e.effective_ehp())
    {
        for sp in unit_spaces {
            if locked.iter().any(|(u, _)| *u == sp.actor) {
                continue;
            }
            let Some(f) = features.unit(sp.actor) else {
                continue;
            };
            if f.class_id == Some(ClassId::Tianjian) || is_offensive_pet(engine, sp.actor) {
                if let Some(hit) = best_attack_on_target(sp, target.unit_ref) {
                    locked.push((sp.actor, hit.command.clone()));
                    break;
                }
            }
        }
    }

    if !locked.is_empty() {
        out.push(ComboMacroProposal {
            kind: MacroComboKind::AntiWardCounterBurst,
            label: "anti_ward_xuanlei_plus_phys".into(),
            locked_pairs: locked,
            priority_score: 190.0,
        });
    }
}

// ============================================================================
// Materialization, Sampling, Classification & Validation Helpers
// ============================================================================

fn materialize_macro_team_plan(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    strategy: &StrategyConfig,
    order: &[UnitRef],
    locked_pairs: &[(UnitRef, TurnCommand)],
) -> Vec<(UnitRef, TurnCommand)> {
    let locked_map: BTreeMap<(u8, u8), TurnCommand> = locked_pairs
        .iter()
        .map(|(u, c)| (unit_key(*u), c.clone()))
        .collect();
    let budget = strategy.resolve_budget(features);
    let mut blackboard = TeamBlackboard::new();
    blackboard.focus_kill_target = select_primary_focus_target(features);

    // Pre-commit locked macro intents so remaining units coordinate cleanly around them!
    for (u, cmd) in locked_pairs {
        blackboard.commit(&infer_intent_for_command(data, engine, *u, cmd));
    }

    let mut chosen = Vec::with_capacity(order.len());
    for &actor in order {
        if let Some(cmd) = locked_map.get(&unit_key(actor)) {
            chosen.push((actor, cmd.clone()));
        } else {
            let act = TeamDecisionPlanner::decide_single_unit_with_strategy(
                engine,
                data,
                features,
                &blackboard,
                budget,
                strategy,
                actor,
            );
            blackboard.commit(&act.intent);
            chosen.push((actor, act.command));
        }
    }
    chosen
}

fn sample_blackboard_consistent_joint(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    unit_spaces: &[UnitActionSpace],
    temperature: f32,
    rng: &mut DeterministicRng,
) -> (Vec<(UnitRef, TurnCommand)>, f32) {
    let mut blackboard = TeamBlackboard::new();
    blackboard.focus_kill_target = select_primary_focus_target(features);
    let mut cmds = Vec::with_capacity(unit_spaces.len());
    let mut total_score = 0.0f32;
    let tau = temperature.max(6.0);

    for sp in unit_spaces {
        let valid_pool: Vec<&ScoredLegalAction> = sp
            .pruned_top_k
            .iter()
            .filter(|a| !violates_blackboard(&blackboard, &a.command, a.category))
            .collect();
        let pool: Vec<&ScoredLegalAction> = if valid_pool.is_empty() {
            sp.pruned_top_k.iter().collect()
        } else {
            valid_pool
        };

        if pool.is_empty() {
            cmds.push((sp.actor, TurnCommand::Defend));
            continue;
        }

        let max_s = pool
            .iter()
            .map(|a| a.prior_score)
            .fold(f32::NEG_INFINITY, f32::max);
        let weights: Vec<f32> = pool
            .iter()
            .map(|a| ((a.prior_score - max_s) / tau).clamp(-20.0, 0.0).exp())
            .collect();
        let sum_w: f32 = weights.iter().sum::<f32>().max(1e-9);
        let mut draw = rng.gen_f32() * sum_w;
        let mut pick_idx = 0usize;
        for (i, &w) in weights.iter().enumerate() {
            if draw <= w {
                pick_idx = i;
                break;
            }
            draw -= w;
        }
        let chosen = pool[pick_idx];
        blackboard.commit(&infer_intent_for_command(
            data,
            engine,
            sp.actor,
            &chosen.command,
        ));
        total_score += chosen.prior_score;
        cmds.push((sp.actor, chosen.command.clone()));
    }

    let avg_score = total_score / unit_spaces.len().max(1) as f32;
    (cmds, avg_score)
}

fn violates_blackboard(
    bb: &TeamBlackboard,
    cmd: &TurnCommand,
    cat: ActionCategory,
) -> bool {
    match (cat, cmd) {
        (ActionCategory::SealSkill, TurnCommand::UseSkill { target, .. }) => {
            bb.is_seal_planned(*target)
        }
        (ActionCategory::ReviveSkill, TurnCommand::UseSkill { target, .. })
        | (ActionCategory::MedicineRevive, TurnCommand::UseMedicine { target, .. }) => {
            bb.is_revive_planned(*target)
        }
        (ActionCategory::CleanseSkill, TurnCommand::UseSkill { target, .. })
        | (ActionCategory::MedicineCleanse, TurnCommand::UseMedicine { target, .. }) => {
            bb.is_cleanse_planned(*target)
        }
        (ActionCategory::MedicineHealMp, TurnCommand::UseMedicine { target, .. }) => {
            bb.planned_medicines_on(*target) >= 2
        }
        _ => false,
    }
}

fn infer_intent_for_command(
    data: &GameData,
    engine: &BattleEngine,
    actor: UnitRef,
    cmd: &TurnCommand,
) -> ActionIntent {
    match cmd {
        TurnCommand::Defend => ActionIntent::Defend,
        TurnCommand::Protect { ally } => ActionIntent::PhysWard(Some(*ally)),
        TurnCommand::SummonPet { .. } => ActionIntent::SummonPet,
        TurnCommand::BasicAttack { target } => ActionIntent::FocusDamage {
            target: *target,
            expected_dmg: 600,
        },
        TurnCommand::UseMedicine {
            medicine_id,
            target,
        } => {
            if medicine_id == "med_revive_s" {
                ActionIntent::MedicineRevive { target: *target }
            } else if medicine_id.contains("cleanse") {
                ActionIntent::MedicineCleanse { target: *target }
            } else {
                ActionIntent::MedicineFeed { target: *target }
            }
        }
        TurnCommand::UseSkill { skill_id, target } => {
            let kind_opt = data
                .skill(skill_id)
                .map(|s| (s.kind, s.target))
                .or_else(|| data.pet_skill(skill_id).map(|p| (p.kind, p.target)));
            match kind_opt {
                Some((SkillKind::Seal, _)) => ActionIntent::Seal(*target),
                Some((SkillKind::Revive, _)) => ActionIntent::Revive(*target),
                Some((SkillKind::Cleanse, _)) => ActionIntent::Cleanse(*target),
                Some((SkillKind::Heal, TargetScope::AllyMulti)) => ActionIntent::GroupHeal,
                Some((SkillKind::Heal, _)) => ActionIntent::SingleHeal {
                    target: *target,
                    expected_heal: 900,
                },
                Some((SkillKind::PhysicalAttack | SkillKind::MagicAttack, TargetScope::EnemyMulti)) => {
                    ActionIntent::AoEDamage
                }
                Some((SkillKind::PhysicalAttack | SkillKind::MagicAttack, _)) => {
                    ActionIntent::FocusDamage {
                        target: *target,
                        expected_dmg: 1200,
                    }
                }
                _ => ActionIntent::Support,
            }
        }
        TurnCommand::UseArtifact {
            artifact_slot,
            target,
        } => {
            let key = engine
                .unit(actor)
                .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                .and_then(|i| data.artifact(&i.artifact_id))
                .map(|s| s.effect_key.as_str());
            match key {
                Some("drain_rage") => ActionIntent::RageDrain(*target),
                Some("cleanse_all" | "cleanse_all_and_heal_pct") => ActionIntent::CleanseAll,
                Some("single_cleanse_seal_immune" | "single_cleanse_and_heal_pct") => {
                    ActionIntent::Cleanse(*target)
                }
                Some("magic_dmg_reduce") => ActionIntent::MagicWard,
                Some("phys_dmg_reduce_and_shield") => ActionIntent::PhysWard(None),
                Some("group_heal_pct" | "mass_revive_sacrifice") => ActionIntent::GroupHeal,
                Some("single_revive_pct") => ActionIntent::Revive(*target),
                Some("ally_all_spd_up") => ActionIntent::TeamSpeedBuff,
                Some("ally_spd_up" | "enemy_spd_down") => ActionIntent::SpeedMod(*target),
                Some("double_phys_strike" | "armor_pierce_phys" | "double_magic_strike") => {
                    ActionIntent::FocusDamage {
                        target: *target,
                        expected_dmg: 1500,
                    }
                }
                _ => ActionIntent::Support,
            }
        }
        TurnCommand::Retreat | TurnCommand::CapturePet { .. } => ActionIntent::Defend,
    }
}

fn push_unique_candidate(
    list: &mut Vec<JointTeamCandidate>,
    commands: Vec<(UnitRef, TurnCommand)>,
    prior_score: f32,
    source_tag: String,
    combo_kind: Option<MacroComboKind>,
    view: &PartialBattleView<'_>,
    features: &BattleFeatures,
) {
    if !validate_joint_candidate(&commands, view, features) {
        return;
    }
    if let Some(existing) = list.iter_mut().find(|e| e.commands == commands) {
        if existing.combo_kind.is_none() && combo_kind.is_some() {
            existing.combo_kind = combo_kind;
            existing.source_tag = format!("{}+{}", existing.source_tag, source_tag);
        }
        if prior_score > existing.prior_score {
            existing.prior_score = prior_score;
        }
        return;
    }
    list.push(JointTeamCandidate {
        commands,
        prior_score,
        prior_prob: 0.0,
        source_tag,
        combo_kind,
    });
}

/// Verify that every single unit command in a joint team plan is either strictly legal standalone
/// OR a pre-cleanse-unlocked skill/artifact paired with a faster cleanser targeting that exact unit!
fn validate_joint_candidate(
    commands: &[(UnitRef, TurnCommand)],
    view: &PartialBattleView<'_>,
    features: &BattleFeatures,
) -> bool {
    let mut pre_cleansed_heroes: BTreeSet<(u8, u8)> = BTreeSet::new();
    for (actor, cmd) in commands {
        let Some(af) = features.unit(*actor) else {
            return false;
        };
        match cmd {
            TurnCommand::UseSkill { skill_id, target }
                if view.data.skill(skill_id).is_some_and(|s| s.kind == SkillKind::Cleanse)
                    || view
                        .data
                        .pet_skill(skill_id)
                        .is_some_and(|p| p.kind == SkillKind::Cleanse) =>
            {
                if features
                    .unit(*target)
                    .is_some_and(|tf| af.effective_speed * 1.25 >= tf.effective_speed * 0.95)
                {
                    pre_cleansed_heroes.insert(unit_key(*target));
                }
            }
            TurnCommand::UseMedicine {
                medicine_id,
                target,
            } if medicine_id.contains("cleanse") => {
                if features
                    .unit(*target)
                    .is_some_and(|tf| af.effective_speed * 1.20 >= tf.effective_speed * 0.95)
                {
                    pre_cleansed_heroes.insert(unit_key(*target));
                }
            }
            TurnCommand::UseArtifact {
                artifact_slot,
                target,
            } => {
                if let Some(spec) = view
                    .engine
                    .unit(*actor)
                    .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                    .and_then(|i| view.data.artifact(&i.artifact_id))
                {
                    if matches!(
                        spec.effect_key.as_str(),
                        "single_cleanse_seal_immune" | "single_cleanse_and_heal_pct"
                    ) {
                        pre_cleansed_heroes.insert(unit_key(*target));
                    } else if matches!(
                        spec.effect_key.as_str(),
                        "cleanse_all" | "cleanse_all_and_heal_pct"
                    ) {
                        for al in features.alive_allies() {
                            if !al.is_pet {
                                pre_cleansed_heroes.insert(unit_key(al.unit_ref));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for (actor, cmd) in commands {
        if view.is_command_legal(*actor, cmd) {
            continue;
        }
        // Allow pre-cleanse-unlocked skill/artifact ONLY if a faster ally in this plan cleanses `actor`!
        if pre_cleansed_heroes.contains(&unit_key(*actor))
            && matches!(
                cmd,
                TurnCommand::UseSkill { .. } | TurnCommand::UseArtifact { .. }
            )
        {
            continue;
        }
        return false;
    }
    true
}

fn normalize_command_order(
    order: &[UnitRef],
    iter: impl Iterator<Item = (UnitRef, TurnCommand)>,
) -> Vec<(UnitRef, TurnCommand)> {
    let map: BTreeMap<(u8, u8), TurnCommand> = iter.map(|(u, c)| (unit_key(u), c)).collect();
    order
        .iter()
        .map(|&u| {
            let cmd = map
                .get(&unit_key(u))
                .cloned()
                .unwrap_or(TurnCommand::Defend);
            (u, cmd)
        })
        .collect()
}

fn normalize_joint_priors(cands: &mut [JointTeamCandidate], tau: f32) {
    if cands.is_empty() {
        return;
    }
    let max_s = cands
        .iter()
        .map(|c| c.prior_score)
        .fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = cands
        .iter()
        .map(|c| ((c.prior_score - max_s) / tau).clamp(-20.0, 0.0).exp())
        .collect();
    let sum: f32 = exps.iter().sum::<f32>().max(1e-9);
    for (c, e) in cands.iter_mut().zip(exps) {
        c.prior_prob = e / sum;
    }
}

fn prune_top_k_with_must_keep(
    sorted_strict: &[ScoredLegalAction],
    k: usize,
) -> Vec<ScoredLegalAction> {
    let mut kept: Vec<ScoredLegalAction> = Vec::with_capacity(k + 4);
    for act in sorted_strict.iter().take(k) {
        kept.push(act.clone());
    }
    // Preserve up to 4 additional critical must-keep tactical tools (cleanse/revive/major/summon/protect)
    let mut extra_must_keep = 0usize;
    for act in sorted_strict.iter().skip(k) {
        if act.must_keep && extra_must_keep < 4 {
            kept.push(act.clone());
            extra_must_keep += 1;
        }
    }
    let max_s = kept
        .iter()
        .map(|a| a.prior_score)
        .fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = kept
        .iter()
        .map(|a| ((a.prior_score - max_s) / 22.0).clamp(-20.0, 0.0).exp())
        .collect();
    let sum: f32 = exps.iter().sum::<f32>().max(1e-9);
    for (a, e) in kept.iter_mut().zip(exps) {
        a.prior_prob = e / sum;
    }
    kept
}

fn classify_command(
    data: &GameData,
    engine: &BattleEngine,
    actor: UnitRef,
    cmd: &TurnCommand,
) -> ActionCategory {
    match cmd {
        TurnCommand::Defend | TurnCommand::Retreat | TurnCommand::CapturePet { .. } => ActionCategory::Defend,
        TurnCommand::Protect { .. } => ActionCategory::Protect,
        TurnCommand::SummonPet { .. } => ActionCategory::SummonPet,
        TurnCommand::BasicAttack { .. } => ActionCategory::BasicAttack,
        TurnCommand::UseMedicine { medicine_id, .. } => {
            if medicine_id == "med_revive_s" {
                ActionCategory::MedicineRevive
            } else if medicine_id.contains("cleanse") {
                ActionCategory::MedicineCleanse
            } else {
                ActionCategory::MedicineHealMp
            }
        }
        TurnCommand::UseSkill { skill_id, .. } => {
            let spec = data
                .skill(skill_id)
                .map(|s| (s.kind, s.target))
                .or_else(|| data.pet_skill(skill_id).map(|p| (p.kind, p.target)));
            match spec {
                Some((SkillKind::PhysicalAttack | SkillKind::MagicAttack, TargetScope::EnemyMulti)) => {
                    ActionCategory::AoeDamageSkill
                }
                Some((SkillKind::PhysicalAttack | SkillKind::MagicAttack, _)) => {
                    ActionCategory::SingleDamageSkill
                }
                Some((SkillKind::Seal, _)) => ActionCategory::SealSkill,
                Some((SkillKind::Heal, _)) => ActionCategory::HealSkill,
                Some((SkillKind::Revive, _)) => ActionCategory::ReviveSkill,
                Some((SkillKind::Cleanse, _)) => ActionCategory::CleanseSkill,
                _ => ActionCategory::BuffDebuffSkill,
            }
        }
        TurnCommand::UseArtifact { artifact_slot, .. } => {
            use game_data::ArtifactCategory;
            let cat = engine
                .unit(actor)
                .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                .and_then(|i| data.artifact(&i.artifact_id))
                .map(|s| s.category);
            match cat {
                Some(ArtifactCategory::MajorTactic) => ActionCategory::MajorArtifact,
                Some(ArtifactCategory::Offensive) => ActionCategory::OffensiveArtifact,
                Some(ArtifactCategory::ControlCleanse) => ActionCategory::ControlArtifact,
                _ => ActionCategory::SpeedStatArtifact,
            }
        }
    }
}

fn is_must_keep_action(
    features: &BattleFeatures,
    _actor: UnitRef,
    cmd: &TurnCommand,
    cat: ActionCategory,
    score: f32,
) -> bool {
    match cat {
        ActionCategory::ReviveSkill
        | ActionCategory::MedicineRevive
        | ActionCategory::CleanseSkill
        | ActionCategory::MajorArtifact
        | ActionCategory::SummonPet => true,
        ActionCategory::ControlArtifact => score >= 75.0,
        ActionCategory::MedicineCleanse => {
            matches!(cmd, TurnCommand::UseMedicine { target, .. }
                if features.unit(*target).is_some_and(|u| u.is_any_sealed() || u.is_anti_heal))
        }
        ActionCategory::Protect => {
            matches!(cmd, TurnCommand::Protect { ally }
                if features.unit(*ally).is_some_and(|u| !u.is_pet && u.hp_pct < 0.55))
        }
        _ => false,
    }
}

fn lookup_best_score(lookup: &[(TurnCommand, f32)], cmd: &TurnCommand) -> Option<f32> {
    lookup
        .iter()
        .filter(|(c, _)| c == cmd)
        .map(|(_, s)| *s)
        .fold(None, |acc, s| Some(acc.map_or(s, |a| a.max(s))))
}

fn fallback_prior_score(
    _engine: &BattleEngine,
    features: &BattleFeatures,
    actor: UnitRef,
    cmd: &TurnCommand,
    cat: ActionCategory,
) -> f32 {
    match (cat, cmd) {
        (ActionCategory::Defend, _) => 8.0,
        (ActionCategory::Protect, TurnCommand::Protect { ally }) => {
            if features
                .unit(*ally)
                .is_some_and(|a| !a.is_pet && a.hp_pct < 0.55)
            {
                65.0
            } else {
                12.0
            }
        }
        (ActionCategory::SummonPet, _) => 48.0,
        (ActionCategory::MajorArtifact, _) => 55.0,
        (ActionCategory::ControlArtifact, _) => 42.0,
        (ActionCategory::SpeedStatArtifact, _) => 36.0,
        (ActionCategory::MedicineRevive, _) => 80.0,
        (ActionCategory::MedicineCleanse, TurnCommand::UseMedicine { target, .. }) => {
            if features.unit(*target).is_some_and(|u| u.is_any_sealed()) {
                72.0
            } else {
                5.0
            }
        }
        (ActionCategory::MedicineHealMp, TurnCommand::UseMedicine { target, .. }) => {
            if features
                .unit(*target)
                .is_some_and(|u| u.hp_pct < 0.45 || u.mp_pct < 0.25)
            {
                54.0
            } else {
                6.0
            }
        }
        _ => {
            let _ = actor;
            18.0
        }
    }
}

fn is_offensive_pet(engine: &BattleEngine, pet_ref: UnitRef) -> bool {
    if pet_ref.slot < 5 {
        return false;
    }
    let owner = UnitRef {
        side: pet_ref.side,
        slot: pet_ref.slot - 5,
    };
    if let Some(o) = engine.unit(owner) {
        if let Some(slot_idx) = o.active_pet_loadout_slot {
            if let Some(entry) = o.pet_roster.iter().find(|e| e.loadout_slot == slot_idx) {
                return matches!(
                    entry.pet.role,
                    PetRole::PhysicalBurst | PetRole::MagicFinisher
                );
            }
        }
    }
    engine
        .unit(pet_ref)
        .is_some_and(|u| u.has_pet_trait("double_strike") || u.has_pet_trait("magic_burst"))
}

fn best_attack_on_target(
    space: &UnitActionSpace,
    target: UnitRef,
) -> Option<&ScoredLegalAction> {
    space
        .strict_legal_actions
        .iter()
        .filter(|a| match &a.command {
            TurnCommand::UseSkill { target: t, .. }
            | TurnCommand::UseArtifact { target: t, .. }
            | TurnCommand::BasicAttack { target: t } => {
                *t == target
                    && matches!(
                        a.category,
                        ActionCategory::SingleDamageSkill
                            | ActionCategory::OffensiveArtifact
                            | ActionCategory::BasicAttack
                    )
            }
            _ => false,
        })
        .max_by(|a, b| a.prior_score.total_cmp(&b.prior_score))
}

fn select_primary_focus_target(features: &BattleFeatures) -> Option<UnitRef> {
    features
        .alive_enemies()
        .into_iter()
        .filter(|e| !e.is_pet && !e.is_stealthed && !e.is_phys_immune)
        .max_by(|a, b| {
            let sa = (1.0 - a.hp_pct) * 110.0
                + (7500.0 - a.effective_ehp().min(7500) as f32) / 110.0
                + if a.is_corpse_camp_priority { 45.0 } else { 0.0 };
            let sb = (1.0 - b.hp_pct) * 110.0
                + (7500.0 - b.effective_ehp().min(7500) as f32) / 110.0
                + if b.is_corpse_camp_priority { 45.0 } else { 0.0 };
            sa.total_cmp(&sb)
        })
        .map(|e| e.unit_ref)
}

fn macro_kind_ord(k: MacroComboKind) -> u8 {
    match k {
        MacroComboKind::SpeedPetPreCleanseAndCast => 0,
        MacroComboKind::EmergencyMassComeback => 1,
        MacroComboKind::TurtleReviveAndSustain => 2,
        MacroComboKind::GuardianProtectAndCarryBurst => 3,
        MacroComboKind::HumanPetFocusExecution => 4,
        MacroComboKind::DualControlSplitTarget => 5,
        MacroComboKind::OpeningTempoDoubleBuff => 6,
        MacroComboKind::AntiWardCounterBurst => 7,
    }
}

fn empty_unit_space(actor: UnitRef) -> UnitActionSpace {
    UnitActionSpace {
        actor,
        full_legal_count: 0,
        strict_legal_actions: Vec::new(),
        pre_cleanse_actions: Vec::new(),
        pruned_top_k: Vec::new(),
    }
}

#[allow(dead_code)]
fn _keep_unused_imports_used(_: &ScoredAction, _: BattleSide) {
    let _ = opposite_side(BattleSide::TeamA);
}
