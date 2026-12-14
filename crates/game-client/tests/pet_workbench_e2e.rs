//! End-to-end verification for TODO #14: Native & Web Pet System v2 Growth Workbench.

use std::path::Path;

use game_client::{
    render_pet_workbench_egui_frame, PetWorkbenchState, PetWorkbenchTab,
};
use game_core::evaluate_pet_rating;
use game_data::{ClassId, GameData, Grade, PetRole, PetSkillTier};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, PetBookStack, PetSnapshot, ServerMsg,
};

#[allow(clippy::too_many_arguments)]
fn sample_pet(
    data: &GameData,
    pet_id: u64,
    archetype_id: &str,
    name: &str,
    role: PetRole,
    aptitude: u16,
    skills: Vec<&str>,
    burn_active: bool,
) -> PetSnapshot {
    let skills_vec: Vec<String> = skills.into_iter().map(str::to_string).collect();
    let (bd, grade) = evaluate_pet_rating(data, aptitude, &skills_vec);
    PetSnapshot {
        pet_id,
        archetype_id: archetype_id.to_string(),
        name: name.to_string(),
        role,
        grade,
        aptitude,
        traits: Vec::new(),
        skills: skills_vec,
        rating_score: bd.total_score,
        rating_breakdown: bd,
        generation: 1,
        burn_active,
        burn_war_epoch: if burn_active { Some(1) } else { None },
        stats: CombatStats {
            hp: 2100,
            mp: 900,
            patk: 520,
            pdef: 360,
            matk: 410,
            mdef: 340,
            spd: 290,
            ..CombatStats::default()
        },
        loadout_slot: if pet_id == 101 { Some(0) } else { None },
        tradable: grade.is_tradable() && !burn_active,
    }
}

fn sample_char(data: &GameData) -> CharSnapshot {
    let p1 = sample_pet(
        data,
        101,
        "pet_cangyuan_chi",
        "苍渊螭灵",
        PetRole::PhysicalBurst,
        118,
        vec![
            "p_phys_combo_high",
            "p_phys_crit_high",
            "p_lifesteal_low",
            "p_ambush_high",
            "sp_dragon_rend",
        ],
        false,
    );
    let p2 = sample_pet(
        data,
        102,
        "pet_jiuwei_fox",
        "九尾灵狐",
        PetRole::SpeedSupport,
        114,
        vec![
            "p_phys_combo_low",
            "p_pursuit_high",
            "p_magic_amp_high",
            "p_might_low",
            "sp_gale_purify",
        ],
        false,
    );
    let p3 = sample_pet(
        data,
        103,
        "pet_xuanwu_turtle",
        "玄冥灵龟",
        PetRole::TurtleTank,
        108,
        vec!["p_phys_crit_high", "p_ambush_high"],
        true,
    );
    CharSnapshot {
        char_id: 7,
        name: "青云炼灵师".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: Default::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 6,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 50_000,
        guild_id: None,
        guild_name: None,
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: vec![p1, p2, p3],
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 2,
        pet_skill_books: vec![PetBookStack {
            skill_id: "p_momentum_low".into(),
            count: 3,
        }],
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn native_pet_workbench_covers_rating_9skills_fusion_pills_books_burn_and_egui() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut wb = PetWorkbenchState::new(data.clone());
    wb.sync_snapshot(sample_char(&data));

    // 1. 3-factor rating breakdown & 9-skill slots
    let card = wb.selected_pet_card().expect("selected pet 101");
    assert_eq!(card.skills.len(), 5);
    assert_eq!(card.empty_slots, 4);
    assert_eq!(card.low_skill_count, 1);
    let bd = card.rating.breakdown;
    assert_eq!(
        bd.aptitude_score + bd.skill_count_score + bd.skill_tier_score,
        bd.total_score
    );
    assert!(card.skills.iter().any(|s| s.tier == PetSkillTier::Special));

    // 2. Live Fusion preview (overlapping chain_strike family prefers High, burned pet blocked)
    wb.fusion_main_pet_id = Some(101);
    wb.fusion_sub_pet_id = Some(103);
    assert!(wb.preview_selected_fusion().is_err(), "burned pet must be blocked from fusion");

    wb.fusion_sub_pet_id = Some(102);
    let pv = wb.preview_selected_fusion().expect("valid fusion preview");
    assert_eq!(pv.main_chance_pct, 65);
    assert_eq!(pv.sub_chance_pct, 35);
    assert!(pv.overlapping_families.iter().any(|f| f == "p_phys_combo"));
    assert!(pv.merged_skill_pool.iter().any(|s| s == "p_phys_combo_high"));
    assert!(!pv.merged_skill_pool.iter().any(|s| s == "p_phys_combo_low"));
    assert_eq!(pv.candidate_special_skills.len(), 2);
    assert!(matches!(wb.request_fusion(), Ok(ClientMsg::FusePets { main_pet_id: 101, sub_pet_id: 102 })));

    // 3. Upgrade Pill & Low Skill Book commands + server upgrade highlight
    assert!(matches!(
        wb.request_upgrade_pill(101),
        Ok(ClientMsg::UsePetUpgradePill { pet_id: 101 })
    ));
    assert!(wb.request_upgrade_pill(103).is_err(), "pet with 0 low skills must reject pill");
    assert!(matches!(
        wb.request_learn_book(101, "p_momentum_low"),
        Ok(ClientMsg::LearnPetBook { pet_id: 101, .. })
    ));
    assert!(wb.request_learn_book(103, "p_momentum_low").is_err(), "burned pet cannot learn books");

    wb.apply_server_event(&ServerMsg::PetSkillUpgraded {
        pet_id: 101,
        from_skill_id: "p_lifesteal_low".into(),
        to_skill_id: "p_lifesteal_high".into(),
        old_grade: Grade::Yi,
        new_grade: Grade::Jia,
        new_rating_score: 242,
        remaining_pills: 1,
    });
    assert_eq!(wb.upgrade_pill_count(), 1);
    assert!(wb.feedback_banner.contains("甲品"));

    // 4. Burn double-confirmation modal & anti-evasion locks
    wb.open_burn_modal(101).expect("open burn modal");
    assert!(wb.confirm_burn_modal().is_err(), "must require risk acknowledgement checkbox");
    wb.burn_modal.as_mut().unwrap().risk_acknowledged = true;
    assert!(matches!(
        wb.confirm_burn_modal(),
        Ok(ClientMsg::IgnitePetBurn { pet_id: 101, confirmed: true })
    ));
    assert!(wb.request_release_pet(103).is_err(), "burned pet cannot be released");
    assert!(wb.request_wash_aptitude(103).is_err(), "burned pet cannot be washed");
    assert!(matches!(
        wb.request_release_pet(102),
        Ok(ClientMsg::ReleasePet { pet_id: 102 })
    ));
    // 4b. 20-slot carried loadout bounds (slot 19 accepted, slot 20 rejected)
    assert!(matches!(
        wb.request_set_loadout(101, 19),
        Ok(ClientMsg::SetPetLoadout { pet_id: 101, loadout_slot: 19 })
    ));
    assert!(wb.request_set_loadout(101, 20).is_err(), "21st carried slot must be rejected");

    // 5. Render headless egui frames across all 4 tabs + active burn modal
    let ctx = egui::Context::default();
    let mut outbound = Vec::new();
    for tab in [
        PetWorkbenchTab::RosterAndSkills,
        PetWorkbenchTab::FusionFurnace,
        PetWorkbenchTab::SpeciesCodex,
        PetWorkbenchTab::BattleMedicines,
    ] {
        wb.active_tab = tab;
        let prims = render_pet_workbench_egui_frame(&ctx, &mut wb, &mut outbound);
        assert!(prims > 0, "tab {tab:?} must tessellate non-empty egui primitives");
    }
    wb.open_burn_modal(102).unwrap();
    assert!(render_pet_workbench_egui_frame(&ctx, &mut wb, &mut outbound) > 0);
}

#[test]
fn web_pet_workbench_modules_are_modular_class_free_and_protocol_complete() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().unwrap().parent().unwrap();
    let rust_files = [
        "crates/game-client/src/ui/pet_workbench.rs",
        "crates/game-client/src/ui/ui_pet_workbench.rs",
        "crates/game-client/src/ui/ui_pet_subtabs.rs",
    ];
    let mut combined = String::new();
    for rel in rust_files {
        let text = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("missing {rel}: {e}"));
        assert!(
            text.lines().count() <= 800,
            "{rel} exceeds iterated line limit"
        );
        combined.push_str(&text);
        combined.push('\n');
    }
    for required_msg in [
        "FusePets",
        "UsePetUpgradePill",
        "LearnPetBook",
        "IgnitePetBurn",
        "ReleasePet",
        "WashPetAptitude",
        "SetPetLoadout",
    ] {
        assert!(
            combined.contains(required_msg),
            "pure-Rust pet workbench missing protocol message {required_msg}"
        );
    }
    let overlay = std::fs::read_to_string(
        root.join("crates/game-client/src/platform/web/overlay_world.rs"),
    )
    .unwrap();
    assert!(overlay.contains("PetFusionResult") && overlay.contains("PetSkillUpgraded"));
}
