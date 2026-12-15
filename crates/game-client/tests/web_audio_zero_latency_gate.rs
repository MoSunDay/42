//! TODO 5.1 Gate: Zero-Latency WebAudio Runtime, OnceLock Resident Catalog,
//! Multi-Variant AudioBuffer Pool, Anti-Swallow 32ms/6-Event Scheduler & -4.5 dB BGM Ducking.

use std::path::Path;
use std::time::Instant;

use game_client::{
    audio_blueprint_variants, build_audio_variants_map, compute_playback_rate_jitter,
    resident_embedded_catalog, resident_embedded_catalog_load_count,
    synthesize_cached_interleaved_pcm, AssetCatalog, BattleClientState, BattleSfxCue,
    BgmDuckEnvelope, ProceduralAudioEngine, SfxDispatchGuard, AUDIO_SAMPLE_RATE,
    BGM_DUCK_ATTACK_SEC, BGM_DUCK_DB, BGM_DUCK_RELEASE_SEC, BGM_DUCK_TARGET_GAIN,
    MAX_SFX_EVENTS_PER_FRAME, SFX_DEDUP_WINDOW_MS,
};
use game_data::{ClassId, FormationPos, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};

fn mk_unit(
    side: BattleSide,
    slot: u8,
    name: &str,
    asset: &str,
    is_pet: bool,
    class_id: Option<ClassId>,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        name: name.to_string(),
        asset_id: asset.to_string(),
        is_pet,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        class_id,
        formation_pos: FormationPos::default_for_slot(slot),
        party_effect: game_data::PartyEffectKind::Balanced,
        hp: 4000,
        max_hp: 4000,
        mp: 1200,
        max_mp: 1200,
        rage: 100,
        max_rage: 150,
        shield: 500,
        alive: true,
        statuses: Vec::new(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        equipped_appearances: Vec::new(),
        appearance: None,
    }
}

fn build_multi_class_battle_snapshot() -> BattleSnapshot {
    let units = vec![
        mk_unit(BattleSide::TeamA, 0, "天剑弟子", "hero_jianxiake", false, Some(ClassId::Tianjian)),
        mk_unit(BattleSide::TeamA, 1, "玄雷弟子", "hero_longtaizi", false, Some(ClassId::Xuanlei)),
        mk_unit(BattleSide::TeamA, 2, "灵虚弟子", "hero_lingxugong", false, Some(ClassId::Lingxu)),
        mk_unit(BattleSide::TeamA, 3, "济世弟子", "hero_xuancaie", false, Some(ClassId::Jishi)),
        mk_unit(BattleSide::TeamA, 5, "灵狐", "pet_linghu", true, None),
        mk_unit(BattleSide::TeamB, 0, "魔修统领", "boss_star_mansion", false, Some(ClassId::Tianjian)),
    ];
    BattleSnapshot {
        battle_id: 5101,
        seed: 5101,
        turn: 1,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity {
            activity_id: "five_peaks_purge".into(),
            stage: 1,
        },
        units,
        encounter_summary: None,
    }
}

#[test]
fn resident_catalog_parses_once_and_slashes_synth_latency_by_at_least_80_pct() {
    let first_pcm = synthesize_cached_interleaved_pcm("sfx_hit_impact", 0).expect("first synth");
    assert!(first_pcm.len() > 1000);
    assert_eq!(resident_embedded_catalog_load_count(), 1);
    let resident_cat = resident_embedded_catalog().expect("resident catalog");
    assert!(resident_cat.audio_ids().count() >= 37);
    assert_eq!(
        resident_cat.visual_ids().count(),
        0,
        "Audio Worker resident catalog must NOT wastefully parse 200+ visual blueprints"
    );

    // Warm variants 0..3 once, then compare old full-catalog load+synth vs resident cached path.
    let iters = 3u32;
    for seed in 0..iters {
        let _ = synthesize_cached_interleaved_pcm("sfx_hit_impact", seed).expect("warm variant");
    }
    let t_old = Instant::now();
    for seed in 0..iters {
        let fresh = AssetCatalog::load_embedded().expect("fresh catalog");
        let buf = fresh.synthesize_audio("sfx_hit_impact", seed as u64).expect("fresh synth");
        assert!(!buf.left.is_empty());
    }
    let old_avg_ms = (t_old.elapsed().as_secs_f64() * 1000.0) / (iters as f64);

    let t_new = Instant::now();
    for seed in 0..iters {
        let pcm = synthesize_cached_interleaved_pcm("sfx_hit_impact", seed).expect("cached synth");
        assert!(pcm.len() > 1000);
    }
    let new_avg_ms = (t_new.elapsed().as_secs_f64() * 1000.0) / (iters as f64);

    assert_eq!(resident_embedded_catalog_load_count(), 1);
    let reduction_pct = (1.0 - (new_avg_ms / old_avg_ms.max(1e-6))) * 100.0;
    assert!(
        reduction_pct >= 80.0,
        "Resident OnceLock catalog+PCM cache must cut per-synth latency >= 80%: old={old_avg_ms:.2}ms vs new={new_avg_ms:.2}ms (drop={reduction_pct:.1}%)"
    );

    // Even a brand-new unseen audio_id skips 100% of catalog parsing (load count stays == 1)
    let unseen = synthesize_cached_interleaved_pcm("sfx_sword_slash", 2).expect("unseen synth");
    assert!(unseen.len() > 1000);
    assert_eq!(resident_embedded_catalog_load_count(), 1);

    let mut engine = ProceduralAudioEngine::new();
    for v in 0..3u64 {
        engine.ensure_synthesized(resident_cat, "sfx_hit_impact", v).expect("prewarm variant");
    }
    let cue = BattleSfxCue::simple("sfx_hit_impact");
    let t_play = Instant::now();
    assert!(engine.trigger_sfx_cue(resident_cat, &cue, 100.0).expect("trigger prewarmed"));
    let play_ms = t_play.elapsed().as_secs_f64() * 1000.0;
    assert!(play_ms < 15.0, "Prewarmed SFX trigger must be < 15ms, got {play_ms:.3}ms");
}

#[test]
fn triple_slash_48ms_and_five_target_65ms_aoe_never_swallowed_and_zero_clipping() {
    assert_eq!(SFX_DEDUP_WINDOW_MS, 32.0);
    assert_eq!(MAX_SFX_EVENTS_PER_FRAME, 6);

    let catalog = resident_embedded_catalog().expect("resident catalog");
    let variants_map = build_audio_variants_map(catalog);
    assert_eq!(variants_map.get("sfx_hit_impact").copied(), Some(3));

    let mut guard = SfxDispatchGuard::new();

    // 1. 剑气三叠 3 连击 @ 0ms, 48ms, 96ms -> zero swallowed, all 3 variants rotated!
    let mut triple_variants = Vec::new();
    for (idx, t_ms) in [0.0, 48.0, 96.0].iter().enumerate() {
        let cue = BattleSfxCue::with_duck("sfx_hit_impact", idx == 2, 1.0);
        let dec = guard
            .decide(&cue, audio_blueprint_variants(catalog, &cue.audio_id), *t_ms)
            .expect("48ms triple-slash hit must NOT be swallowed");
        assert!((0.96..=1.04).contains(&dec.playback_rate));
        triple_variants.push(dec.variant_idx);
        if idx == 2 {
            assert!(dec.duck_bgm, "3rd-hit finisher must carry BGM ducking flag");
        }
    }
    assert_eq!(triple_variants, vec![0, 1, 2]);

    // 2. Duplicate spam within < 32ms IS deduplicated.
    assert!(guard.decide(&BattleSfxCue::simple("sfx_hit_impact"), 3, 108.0).is_none());

    // 3. 九天玄雷 5 目标群攻 @ 65ms stagger -> all 5 hits trigger with zero drops!
    for i in 0..5 {
        let dec = guard.decide(&BattleSfxCue::simple("sfx_thunder_strike"), 3, 200.0 + (i as f64) * 65.0);
        assert!(dec.is_some(), "65ms staggered 5-target AOE hit #{i} was swallowed");
    }

    // 4. Single-frame burst of 6 distinct concurrent SFX cues -> all 6 dispatched!
    let burst: Vec<BattleSfxCue> = [
        "sfx_sword_slash",
        "sfx_hit_impact",
        "sfx_crit_burst",
        "sfx_shield_break",
        "sfx_buff_shield",
        "sfx_heal_aura",
    ]
    .iter()
    .map(|id| BattleSfxCue::simple(*id))
    .collect();
    let decisions = guard.dispatch_frame_batch(&burst, &|id| audio_blueprint_variants(catalog, id), 1000.0);
    assert_eq!(decisions.len(), 6);

    // 5. BGM + 5 simultaneous crit/thunder layers -> zero NaN, zero clipping!
    let mut mixer = ProceduralAudioEngine::new();
    mixer.play_bgm(catalog, "bgm_guild_war_battle", 0.0).expect("bgm");
    for i in 0..5 {
        mixer.trigger_sfx(catalog, "sfx_crit_burst", 1.15).expect("crit burst");
        mixer.trigger_sfx(catalog, "sfx_thunder_strike", 1.10).expect("thunder strike");
        let _ = compute_playback_rate_jitter(i, i as u64);
    }
    let mut pcm = vec![0.0f32; (AUDIO_SAMPLE_RATE as usize / 2) * 2];
    mixer.mix_interleaved_f32(&mut pcm);
    let mut peak = 0.0f32;
    for &s in &pcm {
        assert!(s.is_finite());
        peak = peak.max(s.abs());
    }
    assert!(peak > 0.10 && peak <= 1.0, "peak={peak}");
}

#[test]
fn bgm_sidechain_ducking_and_battle_prewarm_manifest_meet_spec() {
    let mut env = BgmDuckEnvelope::new();
    assert!((env.current_gain() - 1.0).abs() < 1e-5);
    env.trigger(BGM_DUCK_DB);
    let at_peak = env.tick(BGM_DUCK_ATTACK_SEC);
    assert!((at_peak - BGM_DUCK_TARGET_GAIN).abs() < 0.015, "peak={at_peak:.4}");
    let mid = env.tick(BGM_DUCK_RELEASE_SEC * 0.5);
    assert!(mid > at_peak + 0.08 && mid < 0.99, "mid={mid:.4}");
    let recovered = env.tick(BGM_DUCK_RELEASE_SEC * 0.5 + 0.01);
    assert!((recovered - 1.0).abs() < 1e-4, "recovered={recovered:.4}");

    let data = GameData::load_embedded().expect("game data");
    let catalog = resident_embedded_catalog().expect("resident catalog").clone();
    let mut state = BattleClientState::new(
        data,
        catalog,
        UnitRef { side: BattleSide::TeamA, slot: 0 },
        ClassId::Tianjian,
    );
    let snap = build_multi_class_battle_snapshot();
    state.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    let manifest = state.battle_prewarm_audio_manifest();
    assert!(manifest.len() >= 18);
    assert!(manifest.iter().any(|e| e.audio_id == "sfx_hit_impact" && e.priority == 0 && e.variants == 3));
    assert!(manifest.iter().any(|e| e.audio_id == "sfx_triple_combo" && e.variants == 3));
    assert!(manifest.iter().any(|e| e.audio_id == "sfx_thunder_strike" && e.variants == 3));
    assert!(manifest.iter().any(|e| e.audio_id == "sfx_pet_burn_ignite" && e.variants == 3));

    state.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 5101,
        turn: 1,
        events: vec![BattleEvent::DamageDealt {
            actor: UnitRef { side: BattleSide::TeamA, slot: 0 },
            target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            amount: 1450,
            shield_absorbed: 0,
            is_crit: true,
            is_magic_combo: false,
            protected_by: None,
        }],
        snapshot: snap,
    });
    let mut emitted = Vec::new();
    for _ in 0..80 {
        state.tick(0.02);
        emitted.extend(state.drain_pending_sfx_cues());
    }
    assert!(emitted.iter().any(|c| c.audio_id == "sfx_crit_burst" && c.duck_bgm));
}

#[test]
fn web_client_audio_js_modules_pure_functional_zero_class_and_protocol_complete() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let web_dir = root.join("web-client");
    let engine_js = std::fs::read_to_string(web_dir.join("audio_engine.js")).expect("audio_engine.js");
    let worker_js = std::fs::read_to_string(web_dir.join("audio_worker.js")).expect("audio_worker.js");
    let shell_js = std::fs::read_to_string(web_dir.join("boot_shell.js")).expect("boot_shell.js");
    let index_html = std::fs::read_to_string(web_dir.join("index.html")).expect("index.html");
    let build_sh = std::fs::read_to_string(web_dir.join("build_wasm.sh")).expect("build_wasm.sh");

    assert!(engine_js.lines().count() <= 400);
    assert!(worker_js.lines().count() <= 400);
    assert!(shell_js.lines().count() <= 400);

    for (name, src) in [("audio_engine.js", &engine_js), ("audio_worker.js", &worker_js), ("boot_shell.js", &shell_js)] {
        for line in src.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with("//") && !trimmed.starts_with('*') {
                assert!(!trimmed.contains("class "), "Forbidden JS `class` in {name}: {trimmed}");
            }
        }
    }

    assert!(!shell_js.contains(".slice(0, 2)"));
    for tok in [
        "createWebAudioEngine",
        "battle_prewarm_audio_manifest_json",
        "audio_variants_manifest_json",
        "take_pending_sfx_cues_json",
        "desired_bgm_id",
    ] {
        assert!(shell_js.contains(tok), "boot_shell.js missing '{tok}'");
    }
    for tok in [
        "SFX_DEDUP_WINDOW_MS = 32",
        "MAX_SFX_PER_FRAME = 6",
        "BGM_DUCK_DB = -4.5",
        "BGM_DUCK_ATTACK_SEC = 0.020",
        "BGM_DUCK_RELEASE_SEC = 0.260",
        "createDynamicsCompressor",
        "`${audioId}#${variantIdx}`",
        "playbackRate",
    ] {
        assert!(engine_js.contains(tok), "audio_engine.js missing '{tok}'");
    }
    for tok in ["wasm_synthesize_audio_pcm", "\"prewarm\"", "\"synth\"", "pcm.buffer"] {
        assert!(worker_js.contains(tok), "audio_worker.js missing '{tok}'");
    }
    assert!(index_html.contains("audio_engine.js"));
    assert!(build_sh.contains("audio_engine.js"));
}
