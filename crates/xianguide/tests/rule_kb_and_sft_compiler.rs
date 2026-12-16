//! Zero-hallucination compiler tests for DynaReason Typed Rule-KB, 1,000+ CoT/CLI SFT corpus,
//! and Hard-Example Mining.

use game_data::GameData;
use xianguide::telemetry::compiler::{
    compile_full_rule_kb, compile_full_sft_corpus, mine_hard_examples, parse_embedded_life_data,
    QuizErrorStat,
};
use xianguide::telemetry::{
    compute_game_data_sha256, validate_reasoning_sample, validate_rule_card,
};

#[test]
fn full_rule_kb_and_sft_corpus_are_deterministic_pii_free_and_over_1000_samples() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let fp = compute_game_data_sha256(&data);

    let kb1 = compile_full_rule_kb(&data, spec, &fp);
    let kb2 = compile_full_rule_kb(&data, spec, &fp);
    assert_eq!(kb1, kb2, "Rule-KB compilation must be 100% deterministic");
    assert!(
        kb1.len() >= 200,
        "Expected >= 200 typed rule cards across all 9 systems, got {}",
        kb1.len()
    );
    for card in &kb1 {
        validate_rule_card(card).expect("every TypedRuleCard must pass zero-PII validation");
        assert_eq!(card.game_data_sha256, fp);
    }

    let sft1 = compile_full_sft_corpus(&data, spec, &fp);
    let sft2 = compile_full_sft_corpus(&data, spec, &fp);
    assert_eq!(sft1, sft2, "SFT compilation must be 100% deterministic");
    assert!(
        sft1.len() >= 1_000,
        "Expected >= 1,000 zero-hallucination SFT samples, got {}",
        sft1.len()
    );
    for sample in &sft1 {
        validate_reasoning_sample(sample)
            .expect("every GuideReasoningSample must pass zero-PII validation");
        assert_eq!(sample.game_data_sha256, fp);
        if let Some(cli) = &sample.canonical_cli_action {
            let parsed: serde_json::Value =
                serde_json::from_str(cli).expect("canonical_cli_action must be valid JSON");
            assert_eq!(parsed["tool"], "xianmeng-cli");
        }
    }
}

#[test]
fn compiled_rule_kb_and_sft_numerics_match_gamedata_tomls_with_zero_drift() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let fp = compute_game_data_sha256(&data);
    let (life, recipes) = parse_embedded_life_data();

    let kb = compile_full_rule_kb(&data, spec, &fp);
    let sft = compile_full_sft_corpus(&data, spec, &fp);

    // 1. Vigor offline regen == 0 & talisman numbers
    let vigor_card = kb.iter().find(|c| c.rule_id == "kb:life:vigor_bounds").unwrap();
    assert!(vigor_card.object.contains(&format!("offline_regen={}", life.vigor.offline_regen_per_hour)));
    assert!(vigor_card.numeric_bound.as_deref().unwrap().contains(&format!("max={}", life.vigor.max)));
    assert!(recipes.recipes.iter().all(|r| kb.iter().any(|c| c.rule_id == format!("kb:life:recipe:{}", r.id))));

    // 2. Artifact PVE 0 / PVP -1 & grade recharge [1,2,3,5,8]
    let art_card = kb.iter().find(|c| c.rule_id == "kb:artifact:charge_and_recharge_rules").unwrap();
    assert!(art_card.object.contains(&format!(
        "pve_cost={},pvp_cost={},recharge=[{},{},{},{},{}]",
        data.artifacts.pve_charge_cost_per_cast,
        data.artifacts.pvp_charge_cost_per_cast,
        data.artifacts.recharge_by_grade.wu,
        data.artifacts.recharge_by_grade.ding,
        data.artifacts.recharge_by_grade.bing,
        data.artifacts.recharge_by_grade.yi,
        data.artifacts.recharge_by_grade.jia,
    )));

    // 3. Medicine same-turn resistance ladder
    let med_card = kb.iter().find(|c| c.rule_id == "kb:medicine:resistance_ladder").unwrap();
    assert!(med_card.object.contains(&format!("{:?}%", data.medicines.same_turn_reduction_pct)));

    // 4. Gem Lv7-10 potential bonuses & Taixu Spirit Anchor Jade
    for pot in &data.gems.potential_bonus_pct_by_level {
        let gc = kb
            .iter()
            .find(|c| c.rule_id == format!("kb:gem:potential_lv{}", pot.gem_level))
            .expect("gem potential card");
        assert!(gc.object.contains(&format!("+{:.0}%", pot.extra_main_stat_pct)));
        assert!(gc.object.contains(&data.gems.spirit_anchor_jade.name));
    }

    // 4b. Pet high-aptitude endgame positioning & revive 3-turn anti_heal (-70% heal) rules
    let pet_ratio_card = kb
        .iter()
        .find(|c| c.rule_id == "kb:pet:aptitude_and_human_ratio_rule")
        .expect("pet aptitude ratio card");
    assert!(pet_ratio_card.object.contains(&format!(
        "aptitude={}..{}",
        data.pets.rating_formula.aptitude_min, data.pets.rating_formula.aptitude_max
    )));
    let revive_ah_card = kb
        .iter()
        .find(|c| c.rule_id == "kb:combat:revive_anti_heal_rule")
        .expect("revive anti_heal card");
    assert!(revive_ah_card.object.contains("revive_anti_heal_turns=3"));
    assert!(revive_ah_card.object.contains("heal_reduction_pct=70"));
    assert!(sft.iter().any(|s| s.sample_id == "sft:pet:aptitude_vs_geared_human"));
    assert!(sft.iter().any(|s| s.sample_id == "sft:combat:revive_anti_heal_3t_70pct"));
    assert!(sft.iter().any(|s| s.sample_id == "sft:combat:revive_anti_heal_non_stacking_reset"));

    // 5. Formation applies_to_pets == false & Pet max summons/loadout
    let fm_card = kb.iter().find(|c| c.rule_id == "kb:formation:grid_and_pet_exemption").unwrap();
    assert!(fm_card.object.contains(&format!("applies_to_pets={}", data.party_formation.applies_to_pets)));
    let pet_card = kb.iter().find(|c| c.rule_id == "kb:pet:roster_and_capture_curve").unwrap();
    assert!(pet_card.numeric_bound.as_deref().unwrap().contains(&format!(
        "max_loadout={},max_battle_summons={}",
        data.pets.max_loadout_slots, data.pets.max_battle_summons
    )));

    // 6. Equipment burn rules + every class/pet/artifact/activity/map covered in SFT
    let burn_card = kb.iter().find(|c| c.rule_id == "kb:equip:burn_soul_rule").unwrap();
    assert!(burn_card.object.contains(&data.equipment.burn_rules.renewal_elixir_name));
    assert!(data.artifacts.artifacts.iter().all(|a| {
        sft.iter().any(|s| s.sample_id == format!("sft:artifact:{}:pve_vs_pvp", a.id))
    }));
    assert!(data.pets.archetypes.iter().all(|p| {
        sft.iter().any(|s| s.sample_id == format!("sft:pet:arch:{}:profile", p.id))
    }));

    // 7. XianBond (63 humanized NPCs + daily 10-talk/PK/affinity rules) & 7 Daily Guides auto-nav
    assert!(kb.iter().any(|c| c.rule_id == "kb:npc_bond:daily_10_talk_and_zero_loss_pk"));
    assert!(kb.iter().any(|c| c.rule_id == "kb:npc_bond:affinity_6_stages_and_invite_curve"));
    assert!(kb.iter().any(|c| c.rule_id == "kb:daily_guide:auto_nav_7_activities"));
    assert!(data.npcs.npcs.iter().all(|n| {
        kb.iter().any(|c| c.rule_id == format!("kb:npc_bond:npc:{}", n.id))
            && sft.iter().any(|s| s.sample_id == format!("sft:npc_bond:npc:{}:profile", n.id))
    }));
    assert!(data.daily_guides.guides.iter().all(|g| {
        kb.iter().any(|c| c.rule_id == format!("kb:daily_guide:{}", g.activity_id))
            && sft.iter().any(|s| s.sample_id == format!("sft:daily_guide:{}:auto_nav", g.activity_id))
    }));
}

#[test]
fn hard_example_mining_extracts_and_weights_high_error_and_blunder_steps() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let spec = &data.newbie_guide;
    let fp = compute_game_data_sha256(&data);
    let corpus = compile_full_sft_corpus(&data, spec, &fp);

    let telemetry = vec![
        QuizErrorStat {
            step_id: "ch5_02_artifact_recharge_quiz".into(),
            quiz_id: Some("quiz_ch5_artifact_charge".into()),
            wrong_count: 64,
            total_attempts: 100,
            avg_regret_pct: -12.0,
        },
        QuizErrorStat {
            step_id: "ch1_01_world_hud".into(),
            quiz_id: None,
            wrong_count: 1,
            total_attempts: 100,
            avg_regret_pct: -0.5,
        },
    ];

    let mined = mine_hard_examples(&corpus, &telemetry, 0.25);
    assert!(!mined.is_empty(), "high-error artifact quiz step must yield hard examples");
    assert!(mined.iter().all(|m| m.sample.step_id == "ch5_02_artifact_recharge_quiz"));
    assert!(mined.iter().all(|m| m.sample_weight > 2.5 && m.sample_weight <= 6.0));
}
