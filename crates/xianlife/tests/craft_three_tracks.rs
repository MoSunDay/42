use std::collections::BTreeMap;

use game_data::{GameData, Grade};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::craft::alchemy::{execute_alchemy, preview_alchemy_rates};
use xianlife::craft::artifact_craft::{
    compute_initial_artifact_charges, execute_artifact_craft, execute_refine_essence,
};
use xianlife::craft::equip_forge::{collect_equip_forge_materials, execute_equip_forge};
use xianlife::error::LifeError;
use xianlife::ports::{CraftContext, LifeProfile, LifeSkillKind, VigorState};
use xianlife::spec::load_embedded_spec;

fn abundant_materials() -> BTreeMap<String, u32> {
    let ids = [
        "mat_baicao_cloud_silk",
        "mat_qingqiu_spirit_wood",
        "mat_jianzhong_star_steel",
        "mat_canglan_coral_iron",
        "mat_kunlun_frost_marrow",
        "mat_taixu_prime_essence",
        "mat_leize_thunder_amber",
        "mat_huoshan_crimson_gold",
        "mat_youming_abyss_iron",
        "mat_mozhu_ink_jade",
        "mat_salvage_dust",
        "mat_spirit_herb_dew",
        "mat_phoenix_ash_petal",
    ];
    ids.into_iter().map(|id| (id.to_string(), 99_999)).collect()
}

fn make_ctx(
    spec: &xianlife::spec::LifeSkillSpec,
    profession: LifeSkillKind,
    rank: Option<u32>,
    season_score: u64,
    vigor: u32,
    is_commission: bool,
    seed: u64,
) -> CraftContext {
    let bonus = compute_rank_bonus(spec, rank, season_score);
    CraftContext {
        crafter_profile: LifeProfile {
            char_id: 42,
            profession: Some(profession),
            vigor: VigorState {
                current_vigor: vigor,
                ..VigorState::default()
            },
            season_score,
            lifetime_score: season_score,
            total_crafts: 0,
            best_rank: rank,
            last_respec_at_ms: None,
            ..LifeProfile::default()
        },
        crafter_name: "天工匠首".into(),
        bonus,
        is_commission,
        seed,
    }
}

#[test]
fn equip_forge_fixed_stats_inscription_determinism_and_10k_monte_carlo() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");
    let mats = abundant_materials();
    let appearance_id = "app_armor_qingyun_robe";

    // Deterministic replay check.
    let ctx = make_ctx(&spec, LifeSkillKind::EquipForge, Some(1), 5_000, 500, true, 12345);
    let r1 = execute_equip_forge(
        &spec,
        &data,
        &ctx,
        "forge_equip_standard",
        appearance_id,
        100_000,
        &mats,
    )
    .expect("forge 1");
    let r2 = execute_equip_forge(
        &spec,
        &data,
        &ctx,
        "forge_equip_standard",
        appearance_id,
        100_000,
        &mats,
    )
    .expect("forge 2");
    assert_eq!(r1, r2);
    assert_eq!(r1.vigor_spent, 80);
    assert_eq!(r1.next_profile.vigor.current_vigor, 420);
    assert!(r1.score_gained >= 88); // 80 * 1.10 commission minimum

    // Level-free fixed stat invariant across two different appearances of the same slot & grade.
    let armor_spec = data.equip_slot_spec(r1.slot).expect("armor slot");
    assert_eq!(r1.primary_value, armor_spec.fixed_primary(r1.grade));
    assert_eq!(r1.secondary_value, armor_spec.fixed_secondary(r1.grade));
    assert_eq!(r1.is_tradable, r1.grade.is_tradable());

    // Guardrail rejections: wrong profession, missing materials, low vigor.
    let wrong_prof = make_ctx(&spec, LifeSkillKind::Alchemy, Some(1), 5_000, 500, false, 7);
    assert!(matches!(
        execute_equip_forge(&spec, &data, &wrong_prof, "forge_equip_standard", appearance_id, 100_000, &mats),
        Err(LifeError::ProfessionMismatch { .. })
    ));
    let empty_mats = BTreeMap::new();
    assert!(matches!(
        execute_equip_forge(&spec, &data, &ctx, "forge_equip_standard", appearance_id, 100_000, &empty_mats),
        Err(LifeError::InsufficientItem { .. })
    ));
    let low_vigor = make_ctx(&spec, LifeSkillKind::EquipForge, Some(1), 5_000, 40, false, 7);
    assert!(matches!(
        execute_equip_forge(&spec, &data, &low_vigor, "forge_equip_standard", appearance_id, 100_000, &mats),
        Err(LifeError::InsufficientVigor { required: 80, available: 40 })
    ));

    // Masterwork merges appearance materials + salvage dust cleanly.
    let mw_mats = collect_equip_forge_materials(&spec, &data, "forge_equip_masterwork", appearance_id)
        .expect("mw mats");
    assert!(mw_mats.iter().any(|m| m.item_id == "mat_salvage_dust" && m.count == 20));

    // 10,000-trial statistical validation: base (0 bps) vs Top 1 (+1500 bps).
    let trials = 10_000_u32;
    let mut base_bing_plus = 0_u32;
    let mut base_jia = 0_u32;
    let mut top1_bing_plus = 0_u32;
    let mut top1_jia = 0_u32;
    let mut saw_inscription = false;
    let mut base_seed = 0xAA11_u64;
    let mut top1_seed = 0xBB22_u64;

    for _ in 0..trials {
        let c_base = make_ctx(&spec, LifeSkillKind::EquipForge, None, 0, 200, false, base_seed);
        let ob = execute_equip_forge(&spec, &data, &c_base, "forge_equip_standard", appearance_id, 50_000, &mats)
            .expect("base forge");
        base_seed = ob.next_seed;
        if ob.grade.is_tradable() {
            base_bing_plus += 1;
        }
        if ob.grade == Grade::Jia {
            base_jia += 1;
        }

        let c_top = make_ctx(&spec, LifeSkillKind::EquipForge, Some(1), 5_000, 200, false, top1_seed);
        let ot = execute_equip_forge(&spec, &data, &c_top, "forge_equip_standard", appearance_id, 50_000, &mats)
            .expect("top1 forge");
        top1_seed = ot.next_seed;
        if ot.grade.is_tradable() {
            top1_bing_plus += 1;
        }
        if ot.grade == Grade::Jia {
            top1_jia += 1;
        }
        if matches!(ot.grade, Grade::Yi | Grade::Jia) {
            assert!(ot.inscription.is_some());
            saw_inscription = true;
        } else {
            assert!(ot.inscription.is_none());
        }
    }

    assert!(saw_inscription);
    // Expected: base Bing+ ~45.0% (4500), Top 1 Bing+ ~50.49% (5049); base Jia ~2.0%, Top 1 Jia ~2.45%.
    assert!((4_300..=4_700).contains(&base_bing_plus), "base_bing_plus={base_bing_plus}");
    assert!((4_850..=5_250).contains(&top1_bing_plus), "top1_bing_plus={top1_bing_plus}");
    assert!(top1_bing_plus > base_bing_plus + 300);
    assert!((140..=270).contains(&base_jia), "base_jia={base_jia}");
    assert!((185..=315).contains(&top1_jia), "top1_jia={top1_jia}");
}

#[test]
fn alchemy_combat_double_yield_upgrade_and_elixir_no_double_guardrail() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");
    let mats = abundant_materials();

    let base_preview = preview_alchemy_rates(&spec, "alchemy_heal_bing", 0).expect("base preview");
    let top1_preview = preview_alchemy_rates(&spec, "alchemy_heal_bing", 1_500).expect("top1 preview");
    assert_eq!(base_preview.double_yield_chance_bps, 500);
    assert_eq!(top1_preview.double_yield_chance_bps, 1_700);
    assert_eq!(top1_preview.grade_upgrade_chance_bps, 450);

    let elixir_preview = preview_alchemy_rates(&spec, "alchemy_elixir_burn_renewal", 1_500).expect("elixir");
    assert_eq!(elixir_preview.double_yield_chance_bps, 0);
    assert_eq!(elixir_preview.material_refund_chance_bps, 2_500);
    assert_eq!(elixir_preview.bound_wash_bonus_chance_bps, 750);

    // 10,000-trial check on combat medicine (Top 1) + 5,000-trial guardrail check on growth elixir.
    let mut doubled_cnt = 0_u32;
    let mut upgraded_cnt = 0_u32;
    let mut seed = 0xCC33_u64;
    for _ in 0..10_000 {
        let ctx = make_ctx(&spec, LifeSkillKind::Alchemy, Some(1), 4_000, 200, false, seed);
        let out = execute_alchemy(&spec, &data, &ctx, "alchemy_heal_bing", 50_000, &mats).expect("brew");
        seed = out.next_seed;
        if out.double_yield_triggered {
            assert_eq!(out.output_quantity, 2);
            doubled_cnt += 1;
        } else {
            assert_eq!(out.output_quantity, 1);
        }
        if out.upgraded_grade {
            assert_eq!(out.output_grade, Grade::Yi);
            assert_eq!(out.output_medicine_id.as_deref(), Some("med_heal_a"));
            upgraded_cnt += 1;
        }
    }
    assert!((1_550..=1_850).contains(&doubled_cnt), "doubled_cnt={doubled_cnt}");
    assert!((350..=560).contains(&upgraded_cnt), "upgraded_cnt={upgraded_cnt}");

    // Growth elixir NEVER doubles yield across 5,000 trials, while refunding ~25% and bound wash ~7.5%.
    let mut refund_cnt = 0_u32;
    let mut wash_cnt = 0_u32;
    let mut eseed = 0xDD44_u64;
    for _ in 0..5_000 {
        let ctx = make_ctx(&spec, LifeSkillKind::Alchemy, Some(1), 4_000, 200, false, eseed);
        let out = execute_alchemy(&spec, &data, &ctx, "alchemy_elixir_burn_renewal", 50_000, &mats)
            .expect("elixir brew");
        eseed = out.next_seed;
        assert_eq!(out.output_quantity, 1);
        assert!(!out.double_yield_triggered);
        if !out.refunded_materials.is_empty() {
            refund_cnt += 1;
        }
        if out.bonus_bound_item_id.is_some() {
            assert_eq!(out.bonus_bound_item_id.as_deref(), Some("elixir_pet_wash"));
            wash_cnt += 1;
        }
    }
    assert!((1_100..=1_400).contains(&refund_cnt), "refund_cnt={refund_cnt}");
    assert!((290..=470).contains(&wash_cnt), "wash_cnt={wash_cnt}");
}

#[test]
fn artifact_craft_grade_bounds_initial_charges_category_gate_and_essence_proc() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");
    let mats = abundant_materials();

    // Initial charges ladder: 6 (0 bps) -> 9 (Top 1, 1500 bps), strictly <= 30.
    assert_eq!(compute_initial_artifact_charges(&spec, 30, 0), 6);
    assert_eq!(compute_initial_artifact_charges(&spec, 30, 600), 7);
    assert_eq!(compute_initial_artifact_charges(&spec, 30, 1_000), 8);
    assert_eq!(compute_initial_artifact_charges(&spec, 30, 1_500), 9);
    assert_eq!(compute_initial_artifact_charges(&spec, 30, 99_999), 9);

    // Category gate rejects crafting major_tactic with minor recipe and vice versa.
    let ctx = make_ctx(&spec, LifeSkillKind::ArtifactCraft, Some(1), 4_000, 300, false, 99);
    assert!(matches!(
        execute_artifact_craft(&spec, &data, &ctx, "artifact_minor_tactic", "art_taiqing_vase", 100_000, &mats),
        Err(LifeError::InvalidInput(_))
    ));
    assert!(matches!(
        execute_artifact_craft(&spec, &data, &ctx, "artifact_major_tactic", "art_suohun_bell", 100_000, &mats),
        Err(LifeError::InvalidInput(_))
    ));

    // Grade clamping holds across every single one of the 24 artifacts in GameData.
    let mut seed = 0xEE55_u64;
    for art in &data.artifacts.artifacts {
        let recipe_id = if art.category == game_data::ArtifactCategory::MajorTactic {
            "artifact_major_tactic"
        } else {
            "artifact_minor_tactic"
        };
        for _ in 0..20 {
            let c = make_ctx(&spec, LifeSkillKind::ArtifactCraft, Some(1), 4_000, 300, false, seed);
            let out = execute_artifact_craft(&spec, &data, &c, recipe_id, &art.id, 100_000, &mats)
                .expect("cast artifact");
            seed = out.next_seed;
            assert!(out.grade >= art.min_grade && out.grade <= art.max_grade);
            assert_eq!(out.initial_charges, 9);
            assert_eq!(out.max_charges, 30);
        }
    }

    // 10,000-trial check on Spirit Essence Refinement: Top 1 extra crystal rate ~15.0%.
    let mut extra_cnt = 0_u32;
    let mut rseed = 0xFF66_u64;
    for _ in 0..10_000 {
        let c = make_ctx(&spec, LifeSkillKind::ArtifactCraft, Some(1), 4_000, 200, false, rseed);
        let out = execute_refine_essence(&spec, &data, &c, "artifact_refine_essence_minor", 50_000, &mats)
            .expect("refine essence");
        rseed = out.next_seed;
        assert_eq!(out.output_item_id, "item_artifact_essence_minor");
        assert!(out.is_tradable);
        if out.extra_essence_triggered {
            assert_eq!(out.output_quantity, 2);
            extra_cnt += 1;
        } else {
            assert_eq!(out.output_quantity, 1);
        }
    }
    assert!((1_350..=1_650).contains(&extra_cnt), "extra_cnt={extra_cnt}");
}
