use game_client::ui::life_state::LifeClientState;
use game_client::ui::life_workbench::{
    cached_client_life_spec, show_life_workbench_window, LifeWorkbenchSelection, TamingSubTab,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, HeroAppearance, InventoryView, LifeProfileView,
    PetRatingBreakdown, PetSnapshot, WireLifeRankBadge, WireLifeSkillKind,
};
use xianlife::craft::beast_taming::preview_book_taming;
use xianlife::craft::equip_forge::preview_equip_forge_weights;

fn sample_char_snap(data: &GameData) -> CharSnapshot {
    let fams = &data.pet_skills.general_families;
    let sp0 = data.pet_skills.special_skills[0].id.clone();
    CharSnapshot {
        char_id: 1,
        name: "百艺掌门".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 10,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 500_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![
            PetSnapshot {
                pet_id: 101,
                archetype_id: data.pets.archetypes[0].id.clone(),
                name: "青丘灵狐".into(),
                role: data.pets.archetypes[0].role,
                grade: Grade::Yi,
                aptitude: 110,
                traits: vec![],
                skills: vec![
                    sp0,
                    fams[0].low.id.clone(),
                    fams[1].low.id.clone(),
                    fams[2].low.id.clone(),
                ],
                rating_score: 210,
                rating_breakdown: PetRatingBreakdown::default(),
                generation: 1,
                burn_active: false,
                burn_war_epoch: None,
                stats: CombatStats::default(),
                loadout_slot: Some(0),
                tradable: true,
            },
            PetSnapshot {
                pet_id: 102,
                archetype_id: data.pets.archetypes[1].id.clone(),
                name: "玄铁战熊".into(),
                role: data.pets.archetypes[1].role,
                grade: Grade::Bing,
                aptitude: 104,
                traits: vec![],
                skills: vec![fams[3].high.id.clone(), fams[4].high.id.clone()],
                rating_score: 175,
                rating_breakdown: PetRatingBreakdown::default(),
                generation: 1,
                burn_active: false,
                burn_war_epoch: None,
                stats: CombatStats::default(),
                loadout_slot: None,
                tradable: true,
            },
        ],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: InventoryView::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn life_workbench_renders_all_four_tracks_and_matches_xianlife_pure_previews() {
    let data = GameData::load_embedded().expect("game data");
    let spec = cached_client_life_spec(&data);
    let snap = sample_char_snap(&data);
    let ctx = egui::Context::default();

    // Direct zero-divergence preview assertions:
    let top1_w = preview_equip_forge_weights(spec, "forge_equip_standard", 1_500).unwrap();
    assert_eq!(top1_w.jia_bps, 245);
    let guard_p = preview_book_taming(spec, 4, true, 1_500);
    assert_eq!(guard_p.protected_overwrite_risk_bps, 1_891);

    let mut state = LifeClientState {
        profile: LifeProfileView {
            profession: Some(WireLifeSkillKind::BeastTaming),
            current_vigor: 480,
            max_vigor: 1000,
            season_score: 3_200,
            lifetime_score: 6_400,
            total_crafts: 45,
            current_rank: Some(1),
            best_rank: Some(1),
            bonus_bps: 1_500,
            badge: WireLifeRankBadge::GoldSovereign,
            ..LifeProfileView::default()
        },
        profile_loaded: true,
        workbench_open: true,
        ..LifeClientState::default()
    };
    let mut sel = LifeWorkbenchSelection::default();
    sel.book_protected_skill_id = Some(snap.pets[0].skills[0].clone());
    sel.fuse_main_pet_id = Some(101);
    sel.fuse_sub_pet_id = Some(102);

    let mut outbound: Vec<ClientMsg> = Vec::new();
    for track in [
        WireLifeSkillKind::EquipForge,
        WireLifeSkillKind::Alchemy,
        WireLifeSkillKind::ArtifactCraft,
        WireLifeSkillKind::BeastTaming,
    ] {
        sel.track_tab = track;
        for sub in [TamingSubTab::LearnBook, TamingSubTab::FusePets] {
            sel.taming_subtab = sub;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show_life_workbench_window(ui.ctx(), &mut state, &mut sel, &snap, &data, &mut outbound);
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty(), "workbench tab {track:?} must emit egui shapes");
        }
    }
}
