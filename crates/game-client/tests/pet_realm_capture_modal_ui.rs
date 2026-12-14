//! Verification suite for TODO #19:
//! Post-capture 3-factor rating showcase modal (`ServerMsg::PetCapturedNotice`),
//! `Bing+` release double-confirmation guard, wash-pill refund mapping, loadout slot finder,
//! and 「御灵驿站 · 御灵仙使」 supply & hourly spawn history modal.

use std::path::Path;

use game_client::egui_host::EguiHostState;
use game_client::ui::ui_battle_capture::{CAPTURE_TOOL_JADE_NET_ID, CAPTURE_TOOL_ROPE_ID};
use game_client::ui::ui_pet_capture_modal::render_pet_capture_showcase_modal;
use game_client::ui::ui_pet_capture_state::{
    apply_pet_capture_server_msg, first_free_loadout_slot, is_high_grade_release_protected,
    pet_skill_tier_color, wash_pill_refund_for_grade, PetCaptureModalState, PetCaptureUiAction,
};
use game_client::ui::ui_pet_realm_hud::PetRealmHudState;
use game_client::ui::ui_pet_sanctuary_modal::{
    build_pet_supply_market_query, render_pet_sanctuary_supply_modal,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::AssetCatalog;
use game_data::{ClassId, GameData, Grade, ItemCategory, ItemSubCategory, PetRole, PetSkillTier};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, InventoryView, ItemContainer, ItemStackEntry,
    PetRatingBreakdown, PetRealmSpawnState, PetRealmSpawnView, PetSnapshot, ServerMsg,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
}

fn sample_pet(
    pet_id: u64,
    name: &str,
    grade: Grade,
    aptitude: u16,
    rating_score: u16,
    skills: Vec<&str>,
    loadout_slot: Option<u8>,
) -> PetSnapshot {
    PetSnapshot {
        pet_id,
        archetype_id: "pet_chiyu_phoenix".to_string(),
        name: name.to_string(),
        role: PetRole::MagicFinisher,
        grade,
        aptitude,
        traits: vec!["灵焰".to_string()],
        skills: skills.into_iter().map(str::to_string).collect(),
        rating_score,
        rating_breakdown: PetRatingBreakdown {
            aptitude_score: aptitude.saturating_sub(40),
            skill_count_score: 48,
            skill_tier_score: rating_score.saturating_sub(aptitude.saturating_sub(40) + 48),
            total_score: rating_score,
        },
        generation: 1,
        burn_active: false,
        burn_war_epoch: None,
        stats: CombatStats {
            hp: 3600,
            mp: 1400,
            patk: 520,
            pdef: 540,
            matk: 940,
            mdef: 680,
            spd: 620,
            ..CombatStats::default()
        },
        loadout_slot,
        tradable: matches!(grade, Grade::Bing | Grade::Yi | Grade::Jia),
    }
}

fn sample_char(occupied_slots: &[u8]) -> CharSnapshot {
    let pets: Vec<PetSnapshot> = occupied_slots
        .iter()
        .enumerate()
        .map(|(idx, &slot)| {
            sample_pet(
                100 + idx as u64,
                "云灵团",
                Grade::Bing,
                105,
                132,
                vec!["p_aoe_flame_low"],
                Some(slot),
            )
        })
        .collect();
    CharSnapshot {
        char_id: 8001,
        name: "万灵御使".to_string(),
        class_id: ClassId::Lingxu,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_lingxugong".to_string(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "L01".to_string(),
        pos_x: 31,
        pos_y: 35,
        silver: 245_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets,
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 1,
        burn_renewal_elixirs: 1,
        crafting_materials: vec![],
        pet_upgrade_pills: 7,
        pet_skill_books: vec![],
        inventory: InventoryView {
            stacks: vec![
                ItemStackEntry {
                    item_def_id: CAPTURE_TOOL_ROPE_ID.to_string(),
                    count: 12,
                    bound: true,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: CAPTURE_TOOL_JADE_NET_ID.to_string(),
                    count: 3,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "item_pet_lure_incense".to_string(),
                    count: 4,
                    bound: true,
                    container: ItemContainer::Bag,
                },
            ],
            ..InventoryView::default()
        },
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn capture_modal_state_refunds_slot_finder_protection_and_history_reducers() {
    assert_eq!(wash_pill_refund_for_grade(Grade::Wu), 1);
    assert_eq!(wash_pill_refund_for_grade(Grade::Ding), 1);
    assert_eq!(wash_pill_refund_for_grade(Grade::Bing), 3);
    assert_eq!(wash_pill_refund_for_grade(Grade::Yi), 6);
    assert_eq!(wash_pill_refund_for_grade(Grade::Jia), 12);

    assert!(!is_high_grade_release_protected(Grade::Wu));
    assert!(!is_high_grade_release_protected(Grade::Ding));
    assert!(is_high_grade_release_protected(Grade::Bing));
    assert!(is_high_grade_release_protected(Grade::Yi));
    assert!(is_high_grade_release_protected(Grade::Jia));

    assert_ne!(pet_skill_tier_color(PetSkillTier::Low), pet_skill_tier_color(PetSkillTier::High));
    assert_ne!(pet_skill_tier_color(PetSkillTier::High), pet_skill_tier_color(PetSkillTier::Special));

    let snap_partial = sample_char(&[0, 1, 3]);
    assert_eq!(first_free_loadout_slot(&snap_partial, 20), Some(2));
    let full_slots: Vec<u8> = (0..20).collect();
    let snap_full = sample_char(&full_slots);
    assert_eq!(first_free_loadout_slot(&snap_full, 20), None);

    // Market query builder targets Treasure / PetCaptureTool cleanly
    assert_eq!(
        build_pet_supply_market_query(CAPTURE_TOOL_ROPE_ID),
        ClientMsg::MarketQueryFiltered {
            category: Some(ItemCategory::Treasure),
            sub_category: Some(ItemSubCategory::PetCaptureTool),
            item_def_id: Some(CAPTURE_TOOL_ROPE_ID.to_string()),
            grade_filter: None,
            min_price: None,
            max_price: None,
            keyword: None,
        }
    );

    // Reducer queues Ding & Jia capture notices, triggers Bing+ SFX, and records hourly history
    let mut state = PetCaptureModalState::default();
    let ding_pet = sample_pet(501, "幼狐胚子", Grade::Ding, 86, 94, vec!["p_aoe_flame_low"], None);
    apply_pet_capture_server_msg(
        &mut state,
        &ServerMsg::PetCapturedNotice {
            pet: ding_pet,
            source: "pet_realm_hidden".to_string(),
            escrowed: false,
        },
    );
    assert_eq!(state.queue.len(), 1);
    assert_eq!(state.pending_celebration_sfx, None);
    assert!(state.hourly_history.is_empty());

    let jia_pet = sample_pet(
        502,
        "赤霄瑞凤",
        Grade::Jia,
        127,
        214,
        vec!["p_aoe_flame_high", "p_crit_high", "p_special_phoenix_rebirth"],
        None,
    );
    apply_pet_capture_server_msg(
        &mut state,
        &ServerMsg::PetCapturedNotice {
            pet: jia_pet,
            source: "pet_realm_hourly_boss".to_string(),
            escrowed: true,
        },
    );
    assert_eq!(state.queue.len(), 2);
    assert_eq!(state.pending_celebration_sfx, Some("sfx_capture_success"));
    assert_eq!(state.hourly_history.len(), 1);
    assert_eq!(state.hourly_history[0].status_label, "已收归囊中");

    // Hourly spawn updates upsert cleanly by spawn_id
    apply_pet_capture_server_msg(
        &mut state,
        &ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".to_string(),
            spawn: Some(PetRealmSpawnView {
                spawn_id: 900,
                wave_hour_epoch: 472_230,
                archetype_id: "pet_zidian_jiao".to_string(),
                pet_name: "紫电蛟龙".to_string(),
                asset_id: "pet_zidian_jiao".to_string(),
                grade: Grade::Yi,
                rating_score: 174,
                pos_x: 28,
                pos_y: 21,
                state: PetRealmSpawnState::Available,
                engaged_by_name: None,
                expires_at_ms: 1_800_000_000_000,
            }),
            notice: "整点明雷现身".to_string(),
        },
    );
    assert_eq!(state.hourly_history.len(), 2);
    assert_eq!(state.hourly_history[0].status_label, "现身可捕");
}

#[test]
fn showcase_modal_double_confirm_and_sanctuary_supply_modal_render_in_egui() {
    let root = repo_root();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).expect("CJK font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let char_snap = sample_char(&[0]);
    let mut skin = UiSkinCache::new();
    let mut outbound: Vec<ClientMsg> = Vec::new();
    let mut actions: Vec<PetCaptureUiAction> = Vec::new();

    // 1. Render Jia hourly showcase with double-confirm bar active
    let mut state = PetCaptureModalState::default();
    let jia_pet = sample_pet(
        777,
        "赤霄瑞凤",
        Grade::Jia,
        126,
        212,
        vec!["p_aoe_flame_low", "p_aoe_flame_high", "p_special_phoenix_rebirth"],
        None,
    );
    apply_pet_capture_server_msg(
        &mut state,
        &ServerMsg::PetCapturedNotice {
            pet: jia_pet,
            source: "pet_realm_hourly_boss".to_string(),
            escrowed: true,
        },
    );
    state.release_confirm_pet_id = Some(777);

    let mut out1 = host.run_frame(1440, 900, 1.0, |ui, _, _| {
        render_pet_capture_showcase_modal(
            ui.ctx(),
            &mut state,
            Some(&char_snap),
            &data,
            Some(&catalog),
            &mut skin,
            None,
            &mut outbound,
            &mut actions,
        );
    });
    assert!(!out1.shapes.is_empty(), "capture showcase modal must emit paint shapes");
    out1.textures_delta.clear();

    // 2. Render 「御灵驿站 · 御灵仙使」 supply & hourly history modal
    state.queue.clear();
    state.sanctuary_supply_open = true;
    let pet_hud = PetRealmHudState {
        now_ms: 1_700_000_000_000,
        next_hourly_spawn_ms: 1_700_001_800_000,
        ..Default::default()
    };
    let mut out2 = host.run_frame(1440, 900, 2.0, |ui, _, _| {
        render_pet_sanctuary_supply_modal(
            ui.ctx(),
            &mut state,
            &pet_hud,
            Some(&char_snap),
            &data,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    assert!(!out2.shapes.is_empty(), "sanctuary supply modal must emit paint shapes");
    out2.textures_delta.clear();
}
