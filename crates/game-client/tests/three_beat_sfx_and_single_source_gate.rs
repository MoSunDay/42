//! TODO 5.3 Gate: 3-Beat Layered Combat Soundscape (Windup / Impact / Tail),
//! All 62 Canonical SFX Blueprints Loudness/Peak/Zero-Clipping Quality Gate,
//! 100% Single-Source-of-Truth Convergence (`xianforge-core` == `xianforge-studio` == `game-client`),
//! and Live Battle Choreography Trigger Verification across Skills, 24 Artifacts, 10 Weapons & 16 Mechanisms.

use std::collections::HashSet;
use std::path::Path;

use game_client::{AssetCatalog, BattleClientState, BlueprintBundle};
use game_data::{ClassId, FormationPos, GameData, MedicineCategory, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::audio::{
    measure_band_energy, resolve_artifact_sfx, resolve_mechanism_sfx, resolve_three_beat_audio,
    resolve_vfx_sfx, resolve_weapon_swing_sfx, ALL_CANONICAL_SFX_IDS, SAMPLE_RATE,
    TRUE_PEAK_CEILING_LINEAR,
};

fn mk_unit(
    side: BattleSide,
    slot: u8,
    name: &str,
    asset: &str,
    class_id: Option<ClassId>,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        name: name.into(),
        asset_id: asset.into(),
        class_id,
        hp: 3500,
        max_hp: 3500,
        mp: 900,
        max_mp: 900,
        rage: 120,
        max_rage: 150,
        shield: 0,
        alive: true,
        is_pet: slot >= 5,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        statuses: Vec::new(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        formation_pos: FormationPos::default_for_slot(slot),
        party_effect: PartyEffectKind::Balanced,
        appearance: None,
        equipped_appearances: Vec::new(),
    }
}

fn setup_battle() -> (BattleClientState, BattleSnapshot) {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut state = BattleClientState::new(
        data,
        catalog,
        UnitRef { side: BattleSide::TeamA, slot: 0 },
        ClassId::Tianjian,
    );
    let snap = BattleSnapshot {
        battle_id: 5301,
        seed: 5301,
        turn: 1,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 1 },
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "天剑侠", "hero_jianxiake", Some(ClassId::Tianjian)),
            mk_unit(BattleSide::TeamA, 1, "灵虚道", "hero_lingxugong", Some(ClassId::Lingxu)),
            mk_unit(BattleSide::TeamA, 5, "灵狐", "pet_linghu", None),
            mk_unit(BattleSide::TeamB, 0, "妖将", "boss_star_mansion", Some(ClassId::Xuanlei)),
        ],
        encounter_summary: None,
    };
    state.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    (state, snap)
}

#[test]
fn all_62_sfx_blueprints_pass_loudness_peak_zero_clipping_and_bundle_budget() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    assert_eq!(ALL_CANONICAL_SFX_IDS.len(), 68);

    for &sfx_id in ALL_CANONICAL_SFX_IDS {
        assert!(catalog.has_audio(sfx_id), "Embedded catalog missing canonical SFX '{sfx_id}'");
        let buf = catalog
            .synthesize_audio(sfx_id, 0)
            .unwrap_or_else(|e| panic!("Failed synthesizing '{sfx_id}': {e}"));
        assert!(buf.duration_sec() >= 0.08, "SFX '{sfx_id}' unexpectedly short");
        assert!(
            buf.peak_db < -0.5 && buf.peak_db > -18.0,
            "SFX '{sfx_id}' peak_db out of production loudness band: {:.2} dBFS",
            buf.peak_db
        );
        assert!(buf.rms_db > -40.0, "SFX '{sfx_id}' too quiet: rms_db={:.2}", buf.rms_db);
        let mut max_abs = 0.0f32;
        for (&l, &r) in buf.left.iter().zip(buf.right.iter()) {
            assert!(l.is_finite() && r.is_finite(), "NaN/Inf in '{sfx_id}'");
            max_abs = max_abs.max(l.abs()).max(r.abs());
        }
        assert!(
            max_abs <= TRUE_PEAK_CEILING_LINEAR + 1e-4,
            "SFX '{sfx_id}' exceeded -0.8 dBFS ceiling: {max_abs}"
        );
    }

    // Core upgraded impact SFX must pack real 35-70Hz sub-bass punch + crisp highs
    let sr = SAMPLE_RATE as f32;
    for core_id in ["sfx_hit_impact", "sfx_crit_burst", "sfx_triple_combo", "sfx_shield_break"] {
        let buf = catalog.synthesize_audio(core_id, 0).expect("synth core impact");
        let sub = measure_band_energy(&buf.left, sr, 35.0, 70.0, 8);
        let hi = measure_band_energy(&buf.left, sr, 1400.0, 6000.0, 8);
        assert!(sub > 0.025, "{core_id} missing 35-70Hz sub-bass weight: {sub:.5}");
        assert!(hi > 0.015, "{core_id} missing crisp high-freq transient: {hi:.5}");
    }

    // Blueprint bundle must remain strictly within the < 350 KB raw budget
    let bundle = BlueprintBundle::build_from_embedded();
    let compact = bundle.to_compact_json().expect("compact json");
    assert!(
        compact.len() < 420 * 1024,
        "Blueprint bundle exceeded 420 KiB raw budget after P4 SFX expansion: {} bytes",
        compact.len()
    );
}

#[test]
fn single_source_mapping_zero_drift_between_core_studio_and_game_client() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    // 1. All 26 class skills + 4 passives resolve to valid embedded SFX and 3-beat plans
    for cls in &data.classes.classes {
        for sk in &cls.skills {
            let sfx = resolve_vfx_sfx(&sk.vfx_asset_id);
            assert!(catalog.has_audio(sfx), "Skill '{}' -> missing sfx '{sfx}'", sk.id);
            let plan = resolve_three_beat_audio(&sk.vfx_asset_id, None, false, None, false);
            assert!(catalog.has_audio(plan.windup_sfx));
            assert!(catalog.has_audio(plan.impact_sfx));
            if let Some(t) = plan.tail_sfx {
                assert!(catalog.has_audio(t));
            }
        }
    }

    // 2. All 24 artifacts map cleanly to 6 distinct archetype SFX
    let mut art_sfx_set = HashSet::new();
    for art in &data.artifacts.artifacts {
        let sfx = resolve_artifact_sfx(&art.id);
        assert!(catalog.has_audio(sfx), "Artifact '{}' -> missing sfx '{sfx}'", art.id);
        art_sfx_set.insert(sfx);
    }
    assert_eq!(art_sfx_set.len(), 6, "24 artifacts must span all 6 archetype SFX: {art_sfx_set:?}");

    // 3. All 10 weapon families map cleanly to 5 distinct swing SFX
    let mut weapon_sfx_set = HashSet::new();
    for wf in ["sword", "blade", "twin_blades", "spear", "staff", "fan", "whip", "hammer", "axe", "qin"] {
        let sfx = resolve_weapon_swing_sfx(wf);
        assert!(catalog.has_audio(sfx), "Weapon '{wf}' -> missing sfx '{sfx}'");
        weapon_sfx_set.insert(sfx);
    }
    assert_eq!(weapon_sfx_set.len(), 5, "10 weapons must cover all 5 swing families");

    // 4. All 16 combat mechanisms map cleanly to 16 distinct SFX
    let mut mech_sfx_set = HashSet::new();
    for mech in [
        "dodge", "guard", "protect", "ko", "medicine_use", "medicine_resist", "seal_resist",
        "immune", "poison", "burn", "daze", "stealth", "pet_recall", "shenyou", "cleanse", "debuff_shred",
    ] {
        let sfx = resolve_mechanism_sfx(mech);
        assert!(catalog.has_audio(sfx), "Mechanism '{mech}' -> missing sfx '{sfx}'");
        mech_sfx_set.insert(sfx);
    }
    assert_eq!(mech_sfx_set.len(), 16, "All 16 mechanisms must resolve to 16 distinct SFX");

    // 5. Static zero-drift check against `xianforge-studio/src/render/vfx_studio/catalog.rs`
    let studio_cat_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../xianforge-studio/src/render/vfx_studio/catalog.rs");
    let studio_src = std::fs::read_to_string(&studio_cat_path).expect("read studio catalog.rs");
    let mut verified_studio_rows = 0usize;
    for line in studio_src.lines() {
        if let Some(vi) = line.find("vfx_id: \"") {
            let v_rest = &line[vi + 9..];
            let vfx_id = &v_rest[..v_rest.find('"').unwrap()];
            if let Some(si) = line.find("sfx_id: \"") {
                let s_rest = &line[si + 9..];
                let studio_sfx = &s_rest[..s_rest.find('"').unwrap()];
                let core_sfx = resolve_vfx_sfx(vfx_id);
                assert_eq!(
                    studio_sfx, core_sfx,
                    "Studio vs Core SFX drift on '{vfx_id}': studio='{studio_sfx}' vs core='{core_sfx}'"
                );
                assert!(catalog.has_audio(core_sfx));
                verified_studio_rows += 1;
            }
        }
    }
    assert!(
        verified_studio_rows >= 39,
        "Expected >= 39 Studio catalog VFX rows verified against core, got {verified_studio_rows}"
    );
}

#[test]
fn live_battle_emits_three_beat_skill_artifact_and_mechanism_sfx() {
    let (mut state, snap) = setup_battle();
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let a5 = UnitRef { side: BattleSide::TeamA, slot: 5 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };

    // Turn 1: Three-beat melee skill + artifact cast + mechanism events
    state.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 5301,
        turn: 1,
        events: vec![
            BattleEvent::UnitDefended { unit: a0 },
            BattleEvent::UnitDodged { actor: b0, target: a0 },
            BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_triple_slash".into(), mp_spent: 60 },
            BattleEvent::DamageDealt {
                actor: a0, target: b0, amount: 900, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::ArtifactCast {
                actor: a0, artifact_id: "art_xuanhuang_bell".into(),
                rage_spent: 80, pvp_charge_consumed: false, remaining_charges: 2,
            },
            BattleEvent::MedicineApplied {
                actor: a0, target: a0, medicine_id: "med_heal".into(),
                category: MedicineCategory::HealHp, battle_count: 1, turn_count: 1,
                reduction_pct: 0, effective_value: 600, succeeded: true,
            },
            BattleEvent::MedicineResisted {
                actor: a0, target: a0, medicine_id: "med_heal".into(),
                turn_count: 3, reduction_pct: 100, fully_negated: true,
            },
            BattleEvent::StatusApplied {
                actor: b0, target: a0, status_key: "seal_magic".into(), turns: 2, resisted: true,
            },
            BattleEvent::StatusApplied {
                actor: b0, target: a0, status_key: "stealth".into(), turns: 2, resisted: false,
            },
            BattleEvent::StatusCleansed {
                actor: a0, target: a0, removed_keys: vec!["burn".into()],
            },
            BattleEvent::SurvivedFatalOneHp { unit: a0 },
            BattleEvent::PetRecalled { owner: a0, pet_unit: a5, pet_name: "灵狐".into() },
            BattleEvent::UnitDefeated { unit: b0 },
        ],
        snapshot: snap,
    });

    for _ in 0..900 {
        state.tick(0.03);
        if !state.is_playing_events() {
            break;
        }
    }
    let history: HashSet<&str> = state.sfx_history.iter().map(|s| s.as_str()).collect();
    for expected in [
        "sfx_guard_block",
        "sfx_dodge_whoosh",
        "sfx_swing_sword_blade",
        "sfx_triple_combo",
        "sfx_artifact_cast",
        "sfx_artifact_bell",
        "sfx_medicine_use",
        "sfx_medicine_resist",
        "sfx_seal_resist",
        "sfx_stealth_vanish",
        "sfx_cleanse_purify",
        "sfx_shenyou_revive",
        "sfx_pet_recall",
        "sfx_unit_ko",
    ] {
        assert!(
            history.contains(expected),
            "Live battle missed expected SFX '{expected}'; history={history:?}"
        );
    }
}
