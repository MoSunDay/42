use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use game_ai::{BattlePolicy, DecisionBudget, PartialBattleView, UtilityBattlePolicy};
use game_core::battle::{BattleEngine, BattleInitState};
use game_data::GameData;
use shared_proto::{BattleContext, BattleSide, TurnCommand};
use xianarena::balance::patch::{apply_balance_patch, ArtifactPatch, BalancePatch, SkillPatch};
use xianarena::dataset::ingest::ShardFormat;
use xianarena::dataset::schema::{
    compute_unit_legal_mask, extract_omniscient_state, extract_partial_obs, FogOfWarTracker,
};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::ml::{
    encode_omniscient, encode_partial_obs, export_teacher_shards_to_tensors, GoldenTensorBundle,
    SemanticCatalog, BENCH_DIM, ENTITY_DIM, GLOBAL_DIM, MAX_BENCH_TOKENS, NUM_ENTITY_TOKENS,
    SEMANTIC_DIM, TOKENIZER_SCHEMA_VERSION,
};
use xianarena::search::{
    generate_teacher_dataset, BanditAlgorithm, TeacherGenConfig, TeacherSolverMode,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn spawn_midbattle_10v10(
    data: &GameData,
    seed: u64,
    advance_turns: usize,
) -> (BattleEngine, FogOfWarTracker, FogOfWarTracker) {
    let specs_a = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::PotentialLv8);
    let specs_b = TeamCompPreset::FlexXuanlei.build_team_specs(GearTierPreset::PotentialLv8);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamA,
                slot as u8,
                spec,
                seed.wrapping_add(slot as u64 * 97 + 1),
            )
            .expect("build team A unit")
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
                seed.wrapping_add(slot as u64 * 131 + 501),
            )
            .expect("build team B unit")
            .unit_init,
        );
    }
    let init = BattleInitState::new(
        17001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M05".to_string(),
        },
        seed,
        units,
    );
    let mut engine = BattleEngine::new(init, data).expect("create 10v10 engine");
    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    fog_a.observe_field_pets(&engine);
    fog_b.observe_field_pets(&engine);

    let mut pol_a = UtilityBattlePolicy::calibrated_guild_war();
    let mut pol_b = UtilityBattlePolicy::calibrated_guild_war();
    let budget = DecisionBudget::default();

    for _ in 0..advance_turns {
        if engine.is_finished() {
            break;
        }
        let view_a = PartialBattleView::new(&engine, data, BattleSide::TeamA, budget);
        let view_b = PartialBattleView::new(&engine, data, BattleSide::TeamB, budget);
        let out_a = pol_a.decide_team_turn(&view_a);
        let out_b = pol_b.decide_team_turn(&view_b);
        for dec in out_a.decisions {
            let _ = engine.submit_command(dec.actor, dec.command);
        }
        for dec in out_b.decisions {
            let _ = engine.submit_command(dec.actor, dec.command);
        }
        let res = engine.resolve_turn(data).expect("resolve turn");
        fog_a.observe_turn_events(&engine, &res.events);
        fog_b.observe_turn_events(&engine, &res.events);
    }

    (engine, fog_a, fog_b)
}

#[test]
fn semantic_catalog_compiles_all_mechanics_and_reacts_to_live_balance_patch() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let base_cat = SemanticCatalog::compile(&data);

    // 8 core + 26 hero skills + 10 pet active skills + 24 artifacts + 9 medicines = 77
    assert_eq!(base_cat.schema_version, TOKENIZER_SCHEMA_VERSION);
    assert_eq!(base_cat.semantic_dim, SEMANTIC_DIM);
    assert_eq!(base_cat.len(), 77);
    assert_eq!(base_cat.feature_matrix_flat().len(), 77 * SEMANTIC_DIM);

    let sword_idx = base_cat
        .index_of("skill:tianjian_triple_slash")
        .expect("triple slash exists");
    let vase_idx = base_cat
        .index_of("artifact:art_taiqing_vase")
        .expect("taiqing vase exists");
    let pet_cleanse_idx = base_cat
        .index_of("pet_skill:pet_yunling_swift_cleanse")
        .expect("pet yunling skill exists");

    let base_sword_power = base_cat.entries[sword_idx].features[25];
    let base_vase_rage = base_cat.entries[vase_idx].features[28];
    assert!(
        (base_vase_rage - 1.0).abs() < 1e-6,
        "base taiqing vase rage_cost=150 -> 1.0"
    );
    assert_eq!(
        base_cat.entries[pet_cleanse_idx].features[37], 1.0,
        "pet cleanse must expose cleanses_ally tag"
    );

    // Live BalancePatch: adjust hero skill power_pct to 95.0 and artifact rage_cost to 135
    let patch = BalancePatch {
        id: "test_tokenizer_patch".to_string(),
        name: "Test Semantic Patch".to_string(),
        hero_skills: vec![SkillPatch {
            skill_id: "tianjian_triple_slash".to_string(),
            power_pct: Some(95.0),
            power_mult: None,
            mp_cost: None,
            speed_factor: None,
            ignore_def_pct: None,
        }],
        artifacts: vec![ArtifactPatch {
            artifact_id: "art_taiqing_vase".to_string(),
            rage_cost: Some(135),
            power_pct: None,
            power_mult: None,
        }],
        ..BalancePatch::default()
    };
    let applied = apply_balance_patch(&data, &patch, false).expect("apply balance patch");
    let patched_cat = SemanticCatalog::compile(&applied.data);

    assert_eq!(patched_cat.len(), base_cat.len());
    let new_sword_power = patched_cat.entries[sword_idx].features[25];
    let new_vase_rage = patched_cat.entries[vase_idx].features[28];
    assert!(
        (new_sword_power - (95.0 / 200.0)).abs() < 1e-6,
        "patched power_pct feature mismatch: {new_sword_power}"
    );
    assert!(
        (new_sword_power - base_sword_power).abs() > 1e-3,
        "patched power_pct must differ from base"
    );
    assert!(
        (new_vase_rage - (135.0 / 150.0)).abs() < 1e-6,
        "patched rage_cost feature mismatch: {new_vase_rage}"
    );
}

#[test]
fn partial_obs_encoding_zero_leakage_vs_omniscient_encoding() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let (engine, mut fog_a, _) = spawn_midbattle_10v10(&data, 20261702, 3);

    let obs_a = extract_partial_obs(&engine, BattleSide::TeamA, &mut fog_a);
    let omni = extract_omniscient_state(&engine);

    let pt = encode_partial_obs(&obs_a);
    let ot = encode_omniscient(&omni, BattleSide::TeamA);

    assert_eq!(pt.global_ctx.len(), GLOBAL_DIM);
    assert_eq!(pt.entities.len(), NUM_ENTITY_TOKENS * ENTITY_DIM);
    assert_eq!(pt.bench_pets.len(), MAX_BENCH_TOKENS * BENCH_DIM);
    assert!(!pt.is_omniscient);
    assert!(ot.is_omniscient);

    // Strictly verify enemy rows 10..20 have ZERO hidden info in PartialObs
    let mut omni_enemy_has_hidden = false;
    for row in 10..20 {
        let p_row = &pt.entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM];
        let o_row = &ot.entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM];
        for ch in 18..28 {
            assert_eq!(
                p_row[ch], 0.0,
                "FOG LEAK: partial_obs enemy row {row} channel {ch} must be strictly 0.0"
            );
            if o_row[ch] > 0.0 {
                omni_enemy_has_hidden = true;
            }
        }
        assert_eq!(
            p_row[56], 0.0,
            "FOG LEAK: enemy hidden reserve pet count must be 0.0 in partial_obs"
        );
        assert_eq!(
            p_row[58], 0.0,
            "partial_obs is_omniscient flag must be 0.0"
        );
        if o_row[0] > 0.5 {
            assert_eq!(o_row[58], 1.0, "omniscient row flag must be 1.0");
        }
    }
    assert!(
        omni_enemy_has_hidden,
        "omniscient critic view must expose true enemy combat stats"
    );

    // Perturbing hidden enemy stats/rage in OmniscientState MUST NOT affect PartialObs
    let mut omni_mut = omni.clone();
    for u in &mut omni_mut.units {
        if u.unit_ref.side == BattleSide::TeamB {
            u.stats.spd = u.stats.spd.saturating_add(500);
            u.rage = 150;
        }
    }
    let ot_mut = encode_omniscient(&omni_mut, BattleSide::TeamA);
    assert_ne!(
        ot.entities, ot_mut.entities,
        "omniscient tensor must reflect enemy stat/rage perturbation"
    );
}

#[test]
fn action_index_lossless_roundtrip_and_legal_masks() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = SemanticCatalog::compile(&data);
    let (engine, mut fog_a, _) = spawn_midbattle_10v10(&data, 20261703, 2);
    let obs_a = extract_partial_obs(&engine, BattleSide::TeamA, &mut fog_a);

    let mut total_checked = 0usize;
    for ally in &obs_a.ally_units {
        let mask = compute_unit_legal_mask(&engine, ally.unit_ref, &data);
        if !mask.can_act {
            continue;
        }
        let mut cmds: Vec<TurnCommand> = Vec::new();
        for &t in &mask.legal_basic_attack_targets {
            cmds.push(TurnCommand::BasicAttack { target: t });
        }
        if mask.can_defend {
            cmds.push(TurnCommand::Defend);
        }
        for &a in &mask.legal_protect_allies {
            cmds.push(TurnCommand::Protect { ally: a });
        }
        for &s in &mask.legal_summon_slots {
            cmds.push(TurnCommand::SummonPet { loadout_slot: s });
        }
        for sk in &mask.legal_skills {
            for &t in &sk.legal_targets {
                cmds.push(TurnCommand::UseSkill {
                    skill_id: sk.skill_id.clone(),
                    target: t,
                });
            }
        }
        for art in &mask.legal_artifacts {
            for &t in &art.legal_targets {
                cmds.push(TurnCommand::UseArtifact {
                    artifact_slot: art.slot,
                    target: t,
                });
            }
        }
        for med in &mask.legal_medicines {
            for &t in &med.legal_targets {
                cmds.push(TurnCommand::UseMedicine {
                    medicine_id: med.medicine_id.clone(),
                    target: t,
                });
            }
        }

        for cmd in &cmds {
            let enc = match catalog
                .encode_command(BattleSide::TeamA, ally.unit_ref, &ally.artifacts, cmd)
            {
                Some(enc) => enc,
                None => {
                    // Pet v2 active skills are authoritative-legal for BattleEngine/game-ai but
                    // stay outside the frozen 77-entry ML SemanticCatalog until the neural
                    // models are retrained (catalog_size is baked into .xamodel weights).
                    // Any other unencodable legal command is real catalog drift.
                    let TurnCommand::UseSkill { skill_id, .. } = cmd else {
                        panic!("failed to encode legal command {cmd:?}");
                    };
                    assert!(
                        data.pet_skills.find_skill(skill_id).is_some(),
                        "legal command {cmd:?} is missing from SemanticCatalog and is not a Pet v2 skill"
                    );
                    continue;
                }
            };
            let dec = catalog
                .decode_command(BattleSide::TeamA, &ally.artifacts, &enc)
                .unwrap_or_else(|| panic!("failed to decode action index {enc:?}"));
            assert_eq!(
                &dec, cmd,
                "lossless encode/decode round-trip mismatch for {cmd:?}"
            );

            let (cat_mask, tgt_mask) = catalog.encode_legal_masks(
                BattleSide::TeamA,
                ally.unit_ref,
                &ally.artifacts,
                &mask,
                Some(enc.catalog_idx),
            );
            assert_eq!(cat_mask[enc.catalog_idx], 1, "chosen catalog must be legal");
            assert_eq!(
                tgt_mask[enc.target_entity_idx], 1,
                "chosen target must be legal for {cmd:?}"
            );
            total_checked += 1;
        }
    }
    assert!(
        total_checked >= 80,
        "expected >= 80 legal 10v10 commands verified, got {total_checked}"
    );
}

#[test]
fn rust_python_golden_tensor_parity_under_1e6() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = SemanticCatalog::compile(&data);
    let (engine, mut fog_a, mut fog_b) = spawn_midbattle_10v10(&data, 20261704, 4);

    let root = workspace_root();
    let game_data_dir = root.join("crates/game-data/data");
    let py_script = root.join("python/xianarena_ml/tokenizer.py");
    assert!(py_script.exists(), "missing {}", py_script.display());

    let tmp_dir = std::env::temp_dir().join("xianarena_golden_tokenizer_test");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create temp dir");

    let omni = extract_omniscient_state(&engine);

    for (tag, side, tracker) in [
        ("team_a", BattleSide::TeamA, &mut fog_a),
        ("team_b", BattleSide::TeamB, &mut fog_b),
    ] {
        let partial_obs = extract_partial_obs(&engine, side, tracker);
        let partial_tensors = encode_partial_obs(&partial_obs);
        let omniscient_tensors = encode_omniscient(&omni, side);
        let bundle = GoldenTensorBundle {
            schema_version: TOKENIZER_SCHEMA_VERSION,
            game_data_dir: game_data_dir.display().to_string(),
            catalog: catalog.clone(),
            partial_obs,
            partial_tensors,
            omniscient: omni.clone(),
            omniscient_tensors,
        };
        let bundle_path = tmp_dir.join(format!("golden_{tag}.json"));
        fs::write(
            &bundle_path,
            serde_json::to_string(&bundle).expect("serialize golden bundle"),
        )
        .expect("write golden bundle");

        let output = Command::new("python3")
            .arg(&py_script)
            .arg("--verify-golden")
            .arg(&bundle_path)
            .arg("--tol")
            .arg("1e-6")
            .output()
            .expect("failed to execute python3 tokenizer verifier");

        assert!(
            output.status.success(),
            "Python Golden Vector verification failed for {tag}:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        println!(
            "[Golden Vector {tag}] {}",
            String::from_utf8_lossy(&output.stdout).trim()
        );
    }

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn export_teacher_shards_to_tensors_and_numpy_roundtrip() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let py_script = root.join("python/xianarena_ml/tokenizer.py");

    let tmp_base = std::env::temp_dir().join("xianarena_export_tensors_test");
    let _ = fs::remove_dir_all(&tmp_base);
    let shard_dir = tmp_base.join("shards");
    let tensor_dir = tmp_base.join("tensors");

    let tcfg = TeacherGenConfig {
        solver_mode: TeacherSolverMode::SmMcts,
        algorithm: BanditAlgorithm::DecoupledPuct,
        total_battles: 2,
        shard_size: 2,
        max_turns: 4,
        mcts_iterations: 8,
        max_duration_ms: 150,
        is_mcts_worlds: 2,
        rollout_depth: 1,
        root_candidates: 6,
        gamma: 0.96,
        format: ShardFormat::Bincode,
        resume: false,
        seed: 20261705,
        out_dir: shard_dir.clone(),
    };
    generate_teacher_dataset(&data, &tcfg).expect("generate mini teacher shard");

    let report = export_teacher_shards_to_tensors(&data, &shard_dir, &tensor_dir, 500)
        .expect("export tensors");
    assert!(report.samples_exported >= 20);
    assert_eq!(report.catalog_size, 77);
    assert!(report.turn_groups_exported >= 4);

    let output = Command::new("python3")
        .arg(&py_script)
        .arg("--inspect-tensors")
        .arg(&tensor_dir)
        .output()
        .expect("execute python3 tensor inspector");
    assert!(
        output.status.success(),
        "Python NumPy tensor load failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let _ = fs::remove_dir_all(&tmp_base);
}
