//! Verification suite for TODO 1 (XianRustUI):
//! Pure-Rust `egui 0.36` + `egui-wgpu` host, Noto Sans CJK SC font subset loading,
//! procedural icon TextureHandle upload, pointer hit-testing, and Chinese IME event bridging.

use std::path::Path;

use game_client::egui_host::{map_dom_key, EguiHostState};
use game_client::AssetCatalog;
use game_data::Grade;

#[test]
fn egui_host_loads_cjk_subset_renders_chinese_probe_and_captures_pointer_and_ime() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_path = root.join("web-client/fonts/xianmeng_cjk.otf");
    let font_bytes = std::fs::read(&font_path)
        .unwrap_or_else(|e| panic!("missing CJK subset font {}: {e}", font_path.display()));
    assert!(
        font_bytes.len() > 200_000 && font_bytes.len() < 1_500_000,
        "CJK font subset size {} out of expected compact range",
        font_bytes.len()
    );

    let mut host = EguiHostState::new();
    assert!(host.install_cjk_font(b"bad".to_vec()).is_err());
    let installed = host.install_cjk_font(font_bytes.clone()).expect("install CJK font");
    assert_eq!(installed, font_bytes.len());
    assert!(host.cjk_font_loaded());

    // Upload a procedural XianForge pet icon into egui TextureHandle cache
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let t1 = host
        .ensure_procedural_icon(&catalog, "pet_paopao", Grade::Jia, 64)
        .expect("procedural icon texture");
    let t2 = host
        .ensure_procedural_icon(&catalog, "pet_paopao", Grade::Jia, 64)
        .expect("cached procedural icon texture");
    assert_eq!(t1, t2);
    assert_eq!(host.icon_cache_len(), 1);

    // Enable probe window, feed Chinese IME preedit + commit + key events, verify tessellation
    host.diag_visible = true;
    host.set_pixels_per_point(2.0);
    host.push_pointer_move(40.0, 40.0);
    host.push_ime_preedit("xian");
    host.push_ime_commit("仙盟");
    host.push_key("Backspace", true, false, false, false, false);
    host.push_key("Backspace", false, false, false, false, false);
    assert_eq!(map_dom_key("Enter"), Some(egui::Key::Enter));
    assert_eq!(map_dom_key("Escape"), Some(egui::Key::Escape));

    let cjk_loaded = host.cjk_font_loaded();
    let cjk_bytes = host.cjk_font_bytes();
    let mut out = host.run_frame(2560, 1440, 1.0, |ui, open, ime_text| {
        EguiHostState::render_probe_window(ui, open, ime_text, cjk_loaded, cjk_bytes, "WebGpu", 4096);
    });
    assert!(!out.shapes.is_empty(), "egui probe window must emit paint shapes");
    assert!(
        !out.textures_delta.set.is_empty(),
        "first frame with CJK font + icon must emit texture uploads"
    );
    out.textures_delta.clear();

    // Pointer far outside the window must NOT claim pointer input (world click-through works!)
    host.push_pointer_move(1200.0, 680.0);
    let mut out2 = host.run_frame(2560, 1440, 1.016, |ui, open, ime_text| {
        EguiHostState::render_probe_window(ui, open, ime_text, cjk_loaded, cjk_bytes, "WebGpu", 4096);
    });
    out2.textures_delta.clear();
    assert!(!host.wants_pointer(), "pointer outside egui window should pass through to 3D world");
}

#[test]
fn browser_egui_bridge_module_stays_compact_and_class_free() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(
        !root.join("web-client/ui").exists() && !root.join("web-client/styles").exists(),
        "legacy JS/CSS UI overlay directories must stay retired"
    );
    let html = std::fs::read_to_string(root.join("web-client/index.html")).unwrap();
    assert!(html.lines().count() <= 100, "minimal index.html must stay <= 100 lines");
    assert!(!html.contains("rel=\"stylesheet\""), "minimal pure-Rust shell must not load legacy CSS");
    assert!(html.contains("xianmeng-canvas") && html.contains("boot_shell.js"));

    let shell = std::fs::read_to_string(root.join("web-client/boot_shell.js")).unwrap();
    assert!(shell.lines().count() <= 400);
    for (i, line) in shell.lines().enumerate() {
        let t = line.trim_start();
        assert!(
            !t.starts_with("class ") && !t.starts_with("export class "),
            "boot_shell.js:{} violates pure-functional zero-class rule",
            i + 1
        );
    }
    for required in [
        "load_egui_cjk_font",
        "egui_ime_preedit",
        "egui_ime_commit",
        "egui_wants_pointer",
        "egui_wants_keyboard",
        "close_top_rust_window",
    ] {
        assert!(shell.contains(required), "missing pure-Rust shell binding {required}");
    }
}

#[test]
fn pure_rust_egui_shenwu_pet_window_renders_with_cjk_font_and_procedural_icons() {
    use game_client::{PetWorkbenchState, PetWorkbenchTab};
    use game_data::{ClassId, GameData, PetRole};
    use shared_proto::{CharSnapshot, CombatStats, PetRatingBreakdown, PetSnapshot};

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();

    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut wb = PetWorkbenchState::new(data.clone());
    let mut pets = Vec::new();
    for idx in 0..20u8 {
        pets.push(PetSnapshot {
            pet_id: 500 + idx as u64,
            archetype_id: "pet_yunling".into(),
            name: format!("云灵#{:02}", idx + 1),
            role: PetRole::SpeedSupport,
            grade: Grade::Yi,
            aptitude: 112,
            traits: vec![],
            skills: vec!["p_swift_low".into(), "p_stealth_high".into()],
            rating_score: 186,
            rating_breakdown: PetRatingBreakdown::default(),
            generation: 1,
            burn_active: false,
            burn_war_epoch: None,
            stats: CombatStats {
                hp: 2800,
                mp: 900,
                patk: 450,
                pdef: 520,
                matk: 460,
                mdef: 510,
                spd: 580,
                ..CombatStats::default()
            },
            loadout_slot: Some(idx),
            tradable: true,
        });
    }
    wb.sync_snapshot(CharSnapshot {
        char_id: 1,
        name: "问道散修".into(),
        class_id: ClassId::Jishi,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_xuancaie".into(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 5000,
            mp: 2000,
            patk: 800,
            pdef: 900,
            matk: 850,
            mdef: 920,
            spd: 540,
            ..CombatStats::default()
        },
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 120_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets,
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 3,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 4,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    });
    assert_eq!(wb.carried_count(), 20);

    let tid_sm = host.ensure_procedural_icon(&catalog, "pet_paopao", Grade::Yi, 48);
    let tid_lg = host.ensure_procedural_icon(&catalog, "pet_paopao", Grade::Yi, 112);
    assert!(tid_sm.is_some() && tid_lg.is_some());

    let mut open = true;
    let mut outbound = Vec::new();
    for tab in [
        PetWorkbenchTab::RosterAndSkills,
        PetWorkbenchTab::FusionFurnace,
        PetWorkbenchTab::SpeciesCodex,
        PetWorkbenchTab::BattleMedicines,
    ] {
        wb.active_tab = tab;
        let mut out = host.run_frame(1280, 720, 1.0, |ui, _, _| {
            game_client::ui_pet_workbench::show_pet_workbench_window(
                ui.ctx(),
                &mut open,
                &mut wb,
                |_, _, sz| if sz >= 96 { tid_lg } else { tid_sm },
                &mut outbound,
            );
        });
        assert!(!out.shapes.is_empty(), "pure-Rust WASM Pet window tab {tab:?} must emit shapes");
        out.textures_delta.clear();
    }
}

#[test]
fn pure_rust_egui_shenwu_battle_rail_and_summon_dialog_render_cleanly() {
    use game_client::ui::ui_battle_rail::{show_battle_rust_hud, BattleRailUiState};
    use game_client::{BattleClientState, CommandTab};
    use game_data::{ClassId, GameData, PetRole};
    use shared_proto::{
        BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, CombatStats,
        PetRatingBreakdown, PetSnapshot, ServerMsg, UnitRef,
    };

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();

    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut battle = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Tianjian);
    battle.pet_roster = (0..20u8)
        .map(|slot| PetSnapshot {
            pet_id: 900 + slot as u64,
            archetype_id: "pet_yunling".into(),
            name: format!("战宠#{:02}", slot + 1),
            role: PetRole::SpeedSupport,
            grade: Grade::Yi,
            aptitude: 114,
            traits: vec![],
            skills: vec!["p_swift_low".into(), "p_stealth_high".into()],
            rating_score: 185,
            rating_breakdown: PetRatingBreakdown::default(),
            generation: 1,
            burn_active: false,
            burn_war_epoch: None,
            stats: CombatStats { hp: 2800, mp: 850, patk: 450, pdef: 520, matk: 450, mdef: 500, spd: 590, ..CombatStats::default() },
            loadout_slot: Some(slot),
            tradable: true,
        })
        .collect();
    battle.apply_server_msg(ServerMsg::BattleStart(BattleSnapshot {
        battle_id: 42,
        turn: 1,
        seed: 7,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity { activity_id: "dao_sparring".into(), stage: 1 },
        units: vec![
            BattleUnitSnapshot {
                unit_ref: self_ref,
                name: "青云剑客".into(),
                is_pet: false,
                class_id: Some(ClassId::Tianjian),
                asset_id: "hero_jianxiake".into(),
                appearance: None,
                equipped_appearances: vec![],
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                hp: 4500, max_hp: 4500, mp: 1800, max_mp: 1800,
                rage: 50, max_rage: 150, shield: 0, alive: true,
                summons_used: 1, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![],
                formation_pos: Default::default(),
                party_effect: Default::default(),
            },
            BattleUnitSnapshot {
                unit_ref: UnitRef { side: BattleSide::TeamA, slot: 5 },
                name: "战宠#01".into(),
                is_pet: true,
                class_id: None,
                asset_id: "pet_paopao".into(),
                appearance: None,
                equipped_appearances: vec![],
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                hp: 2800, max_hp: 2800, mp: 850, max_mp: 850,
                rage: 0, max_rage: 0, shield: 0, alive: true,
                summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![],
                formation_pos: Default::default(),
                party_effect: Default::default(),
            },
            BattleUnitSnapshot {
                unit_ref: UnitRef { side: BattleSide::TeamB, slot: 0 },
                name: "演武弟子".into(),
                is_pet: false,
                class_id: Some(ClassId::Lingxu),
                asset_id: "hero_lingxugong".into(),
                appearance: None,
                equipped_appearances: vec![],
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                hp: 4200, max_hp: 4200, mp: 1500, max_mp: 1500,
                rage: 30, max_rage: 150, shield: 0, alive: true,
                summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![],
                formation_pos: Default::default(),
                party_effect: Default::default(),
            },
        ],
        encounter_summary: None,
    }));

    let mut rail = BattleRailUiState {
        drawer_open: true,
        drawer_tab: CommandTab::SummonPets,
        ..Default::default()
    };
    let mut outbound = Vec::new();
    let tid = host.ensure_procedural_icon(&catalog, "pet_paopao", Grade::Yi, 48);
    let mut out = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        show_battle_rust_hud(ui.ctx(), &mut battle, &mut rail, |_, _, _| tid, &mut outbound);
    });
    assert!(!out.shapes.is_empty(), "pure-Rust battle rail + 2-column summon dialog must emit shapes");
    out.textures_delta.clear();
}

#[test]
fn pure_rust_egui_login_wanderer_creator_and_sect_hall_full_flow() {
    use game_client::ui_auth_creator::{
        show_auth_creator_overlay_with_catalog, AuthCreatorUiState, AuthStage,
    };
    use game_client::ui_sect_hall::{show_sect_hall_ui_with_catalog, SectHallUiState};
    use game_data::{ClassId, GameData};
    use shared_proto::{
        CharSnapshot, ClientMsg, CombatStats, GameErrorCode, HeroGender, ServerMsg,
    };

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();

    // 1. Stage 1 Login Modal rendering & Login emission (with declarative UI 9-slice skins)
    let mut auth = AuthCreatorUiState::new();
    let mut yaw = 0.0f32;
    let mut outbound = Vec::new();
    let mut out = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        show_auth_creator_overlay_with_catalog(
            ui.ctx(), &mut auth, Some(&catalog), true, 1.0, &mut yaw, &mut outbound,
        );
    });
    assert!(!out.shapes.is_empty(), "pure-Rust Login modal must emit paint shapes");
    assert!(auth.skin.loaded_count() >= 6, "Login modal must compile declarative UI skins");
    out.textures_delta.clear();

    auth.submit_login(true, false, &mut outbound);
    assert!(outbound.is_empty() && auth.status_is_error, "empty credentials must be rejected locally");
    auth.fill_random_account();
    auth.password = "pass1234".into();
    auth.submit_login(true, false, &mut outbound);
    assert!(matches!(outbound.last(), Some(ClientMsg::Login { .. })));

    // 2. Server LoginOk(has_char=false) -> Stage 2 Plain-Robe 3D Wanderer Creator
    auth.apply_server_msg(&ServerMsg::LoginOk {
        session_token: "tok-test".into(),
        has_char: false,
    });
    assert_eq!(auth.stage, AuthStage::CreateWanderer);
    assert_eq!(auth.stage_str(), "create");
    auth.switch_gender(HeroGender::Female);
    auth.randomize_appearance();
    auth.closeup = true;
    assert_eq!(auth.appearance.gender, HeroGender::Female);

    let mut out2 = host.run_frame(1280, 720, 1.1, |ui, _, _| {
        show_auth_creator_overlay_with_catalog(
            ui.ctx(), &mut auth, Some(&catalog), true, 1.1, &mut yaw, &mut outbound,
        );
    });
    assert!(!out2.shapes.is_empty(), "pure-Rust Plain-Robe Face Sculptor must emit paint shapes");
    assert!(auth.skin.loaded_count() >= 14, "Login + Creator must compile declarative UI skins");
    out2.textures_delta.clear();

    outbound.clear();
    auth.submit_create_wanderer(true, &mut outbound);
    assert!(matches!(
        outbound.as_slice(),
        [ClientMsg::CreateWanderer { appearance, .. }] if appearance.gender == HeroGender::Female
    ));

    // 3. Server CharSnapshot (un-sected wanderer) -> In-Game Guide Banner & Four-Sect Hall
    let mut snap = CharSnapshot {
        char_id: 77,
        name: auth.char_name.clone(),
        class_id: ClassId::Tianjian,
        sect_chosen: false,
        appearance: auth.appearance.clone(),
        hero_asset_id: "hero_plain_female".into(),
        unlocked_skills: vec![],
        skill_points_total: 0,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 11,
        pos_y: 9,
        silver: 1000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    };
    auth.apply_server_msg(&ServerMsg::CharSnapshot(Box::new(snap.clone())));
    assert_eq!(auth.stage, AuthStage::InGame);

    let mut sect_ui = SectHallUiState::default();
    let mut out_banner = host.run_frame(1280, 720, 1.2, |ui, _, _| {
        show_sect_hall_ui_with_catalog(
            ui.ctx(), &mut sect_ui, Some(&catalog), &mut auth.skin, Some(&snap), &data, false, &mut outbound,
        );
    });
    assert!(!out_banner.shapes.is_empty(), "un-sected wanderer must see floating sect guide banner");
    out_banner.textures_delta.clear();

    // Open Four-Sect Initiation Hall modal and render all 4 sects (pentagon radar + passive + 6 skills)
    sect_ui.modal_open = true;
    for cls in [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi] {
        sect_ui.selected_sect = cls;
        let mut out_modal = host.run_frame(1280, 720, 1.3, |ui, _, _| {
            show_sect_hall_ui_with_catalog(
                ui.ctx(), &mut sect_ui, Some(&catalog), &mut auth.skin, Some(&snap), &data, false, &mut outbound,
            );
        });
        assert!(!out_modal.shapes.is_empty(), "Four-Sect Initiation Hall modal must render for {cls:?}");
        out_modal.textures_delta.clear();
    }

    outbound.clear();
    sect_ui.selected_sect = ClassId::Lingxu;
    sect_ui.pledge_selected_sect(&mut outbound);
    assert_eq!(outbound, vec![ClientMsg::SelectSect { class_id: ClassId::Lingxu }]);
    assert!(!sect_ui.modal_open);
    // Verify error recovery re-enables pledge and surfaces server rejection
    sect_ui.apply_server_msg(&ServerMsg::Error {
        code: GameErrorCode::BadRequest,
        message: "拜师临时校验失败".into(),
    });
    assert!(!sect_ui.pending_pledge && sect_ui.modal_open && sect_ui.status_error.is_some());

    // Once sect_chosen == true, neither guide banner nor modal paints
    snap.sect_chosen = true;
    snap.class_id = ClassId::Lingxu;
    sect_ui.apply_server_msg(&ServerMsg::CharSnapshot(Box::new(snap.clone())));
    assert!(!sect_ui.modal_open && sect_ui.status_error.is_none());
    let mut out_done = host.run_frame(1280, 720, 1.4, |ui, _, _| {
        show_sect_hall_ui_with_catalog(
            ui.ctx(), &mut sect_ui, Some(&catalog), &mut auth.skin, Some(&snap), &data, false, &mut outbound,
        );
    });
    assert!(out_done.shapes.is_empty(), "sected character must not see initiation banner/modal");
    out_done.textures_delta.clear();
}

#[test]
fn pure_rust_egui_world_hud_minimap_chat_and_party_5x3_formation() {
    use game_client::party_panel::PartyPanelState;
    use game_client::ui::ui_skin::UiSkinCache;
    use game_client::ui_chat_links::format_chat_item_link;
    use game_client::ui_party_formation::{show_party_formation_window_with_catalog, PartyFormationUiState};
    use game_client::ui_world_chat::{show_world_chat_panel_with_catalog, ChatChannel, WorldChatUiState};
    use game_client::ui_world_hud::{show_world_rust_hud_with_catalog, WorldHudContext, WorldHudUiState};
    use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
    use shared_proto::{
        CharSnapshot, ClientMsg, CombatStats, GuildCommand, PartyGoalTag, PartyMemberStatus,
        PartyMemberView, PartySnapshot, ServerMsg,
    };

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let map_data = data
        .map("M01")
        .and_then(|spec| catalog.load_map(&spec.map_grid_id).ok())
        .expect("M01 map grid");

    let snap = CharSnapshot {
        char_id: 101,
        name: "青云道君".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_jianxiake".into(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 4800,
            mp: 1900,
            patk: 820,
            pdef: 760,
            matk: 640,
            mdef: 720,
            spd: 540,
            ..CombatStats::default()
        },
        map_id: "M01".into(),
        pos_x: 11,
        pos_y: 9,
        silver: 55_000,
        guild_id: Some(7),
        guild_name: Some("昆仑仙盟".into()),
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 2,
        burn_renewal_elixirs: 1,
        crafting_materials: vec![],
        pet_upgrade_pills: 3,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    };

    // 1. World HUD + Minimap + World Teleport Modal
    let mut hud_ui = WorldHudUiState {
        stats_open: true,
        world_map_open: true,
        ..Default::default()
    };
    let mut chat_ui = WorldChatUiState::default();
    let link_tok = format_chat_item_link("item", Grade::Jia, "spirit_anchor_jade", "太虚定灵玉");
    chat_ui.append_link_token(&link_tok);
    let mut outbound = Vec::new();
    chat_ui.submit_input(Some(&snap), &mut outbound);
    assert!(
        matches!(outbound.as_slice(), [ClientMsg::Guild(GuildCommand::Chat { message })] if message.contains("spirit_anchor_jade")),
        "chat input with guild must dispatch GuildCommand::Chat directly over binary /ws"
    );
    chat_ui.apply_server_msg(
        &ServerMsg::GuildChatBroadcast {
            sender_char_id: 7,
            sender_name: "掌门".into(),
            message: format!("快看这枚 {link_tok}"),
        },
        &data,
    );
    chat_ui.active_channel = ChatChannel::All;

    // 2. Party Panel + Interactive 5x3 Formation Board
    let mut party_panel = PartyPanelState::new();
    party_panel.apply_server_msg(&ServerMsg::PartySnapshot(Some(PartySnapshot {
        party_id: 9,
        leader_char_id: 101,
        goal_tag: PartyGoalTag::StarMansion,
        auto_approve: true,
        in_battle: false,
        members: vec![
            PartyMemberView {
                char_id: 101,
                slot_idx: 0,
                name: "青云道君".into(),
                class_id: ClassId::Tianjian,
                hero_asset_id: "hero_jianxiake".into(),
                guild_id: Some(7),
                guild_name: Some("昆仑仙盟".into()),
                map_id: "M01".into(),
                pos_x: 11,
                pos_y: 9,
                status: PartyMemberStatus::Leader,
                formation_pos: FormationPos::new(2, 1),
                effect: PartyEffectKind::Offense,
                in_battle: false,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
            },
            PartyMemberView {
                char_id: 102,
                slot_idx: 1,
                name: "妙手仙子".into(),
                class_id: ClassId::Jishi,
                hero_asset_id: "hero_xuancaie".into(),
                guild_id: Some(7),
                guild_name: Some("昆仑仙盟".into()),
                map_id: "M01".into(),
                pos_x: 11,
                pos_y: 10,
                status: PartyMemberStatus::Following,
                formation_pos: FormationPos::new(3, 2),
                effect: PartyEffectKind::Vitality,
                in_battle: false,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
            },
        ],
        pending_applications: vec![],
    })));
    let mut party_ui = PartyFormationUiState {
        open: true,
        ..Default::default()
    };

    let mut actions = Vec::new();
    let mut skin = UiSkinCache::new();
    let peers = [(14.0f32, 10.0f32)];
    let mut out = host.run_frame(1280, 720, 2.0, |ui, _, _| {
        let wctx = WorldHudContext {
            char_snap: &snap,
            game_data: &data,
            active_map_id: "M01",
            active_map: Some(&map_data),
            player_tile: (11.0, 9.0),
            walk_dest_tile: Some((18, 12)),
            peer_tiles: &peers,
            party_member_count: 2,
            has_party_invite: false,
        };
        show_world_rust_hud_with_catalog(ui.ctx(), &mut hud_ui, &wctx, Some(&catalog), &mut skin, &mut outbound, &mut actions);
        let _ = show_world_chat_panel_with_catalog(ui.ctx(), &mut chat_ui, Some(&snap), &data, Some(&catalog), &mut skin, &mut outbound);
        show_party_formation_window_with_catalog(ui.ctx(), &mut party_ui, &mut party_panel, &snap, &data, Some(&catalog), &mut skin, &mut outbound);
    });
    assert!(
        !out.shapes.is_empty(),
        "pure-Rust World HUD + Minimap + Chat + 5x3 Party Formation must emit paint shapes"
    );
    assert!(
        skin.loaded_count() >= 10,
        "World HUD + Minimap + Chat + Party Formation must compile declarative Guofeng UI skins (got {})",
        skin.loaded_count()
    );
    out.textures_delta.clear();
}

#[test]
fn pure_rust_egui_growth_workbench_social_market_and_bag_render_cleanly() {
    use game_client::ui::ui_growth::show_growth_window_with_catalog;
    use game_client::ui::ui_skin::UiSkinCache;
    use game_client::ui::ui_social::show_social_window_with_catalog;
    use game_client::{GrowthPanelState, GrowthTab, SocialPanelState, SocialTab, XianItemUiState};
    use game_data::{ClassId, EquipSlot, GameData};
    use shared_proto::{
        CharSnapshot, CombatStats, EquipSnapshot, ItemContainer, MarketItemPayload,
        MarketListingView, ServerMsg,
    };

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).unwrap();
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).unwrap();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();

    let snap = CharSnapshot {
        char_id: 202,
        name: "锻造大宗师".into(),
        class_id: ClassId::Xuanlei,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_xuanleidian".into(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats { hp: 4600, mp: 2400, matk: 950, spd: 520, ..CombatStats::default() },
        map_id: "M01".into(),
        pos_x: 11,
        pos_y: 9,
        silver: 88_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 2,
        burn_renewal_elixirs: 2,
        crafting_materials: vec![],
        pet_upgrade_pills: 2,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    };

    let mut growth = GrowthPanelState::new(data.clone());
    growth.sync_char(snap.clone());
    let mut social = SocialPanelState::new(data.clone());
    social.apply_server_msg(ServerMsg::CharSnapshot(Box::new(snap.clone())));
    social.apply_server_msg(ServerMsg::MarketListings {
        listings: vec![MarketListingView {
            listing_id: 901,
            seller_char_id: 888,
            seller_name: "百宝阁主".into(),
            grade: Grade::Jia,
            price_silver: 18_800,
            item_def_id: "equip_tianxuan_armor".into(),
            category: "equipment".into(),
            sub_category: "armor".into(),
            item: MarketItemPayload::Equipment(EquipSnapshot {
                item_id: 501,
                item_def_id: "equip_tianxuan_armor".into(),
                slot: EquipSlot::Armor,
                grade: Grade::Jia,
                name: "青云流霞袍".into(),
                appearance_id: "app_armor_qingyun_robe".into(),
                identified: true,
                primary_value: 280,
                secondary_value: 420,
                affixes: vec![],
                gem_kind: None,
                gem_level: 6,
                potential_active: false,
                activated_war_epoch: None,
                extension_charges: 0,
                burn_active: false,
                burn_war_epoch: None,
                burn_renewal_charges: 0,
                burn_withered_epoch: None,
                enlightenment: None,
                tradable: true,
                equipped: false,
                container: ItemContainer::Bag,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            }),
        }],
    });
    social.start_market_tryon(901, false).expect("3D try-on preview must start");

    let mut item_ui = XianItemUiState::new();
    let mut skin = UiSkinCache::new();
    item_ui.open_tab("bag");

    let mut outbound = Vec::new();
    let mut g_open = true;
    for tab in [
        GrowthTab::EquipmentAndGems,
        GrowthTab::ForgeWorkshop,
        GrowthTab::Enlightenment,
        GrowthTab::ArtifactRecharge,
        GrowthTab::TalentRoutes,
    ] {
        growth.active_tab = tab;
        let mut out = host.run_frame(1280, 720, 3.0, |ui, _, _| {
            show_growth_window_with_catalog(
                ui.ctx(),
                &mut g_open,
                &mut growth,
                Some(&catalog),
                &mut skin,
                Some(&mut item_ui.icon_cache),
                &mut outbound,
            );
        });
        assert!(!out.shapes.is_empty(), "Growth tab {tab:?} must emit paint shapes");
        out.textures_delta.clear();
    }

    let mut s_open = true;
    for tab in [
        SocialTab::GuildHall,
        SocialTab::GuildWar,
        SocialTab::WorldDropCodex,
        SocialTab::MarketAPlus,
    ] {
        social.active_tab = tab;
        let mut out = host.run_frame(1280, 720, 3.1, |ui, _, _| {
            show_social_window_with_catalog(
                ui.ctx(),
                &mut s_open,
                &mut social,
                Some(&catalog),
                &mut skin,
                Some(&mut item_ui.icon_cache),
                &mut outbound,
            );
        });
        assert!(!out.shapes.is_empty(), "Social/Market tab {tab:?} must emit paint shapes");
        out.textures_delta.clear();
    }

    for tab in ["bag", "warehouse", "market"] {
        item_ui.open_tab(tab);
        let mut out = host.run_frame(1280, 720, 3.2, |ui, _, _| {
            item_ui.paint_all_skinned(ui.ctx(), Some(&snap), &data, Some(&catalog), &mut skin);
        });
        assert!(!out.shapes.is_empty(), "XianItem {tab} tab must emit paint shapes");
        out.textures_delta.clear();
    }
    assert!(skin.loaded_count() >= 7, "Growth/Social/Bag must compile declarative UI skins");
    assert!(
        item_ui.icon_cache.len() >= 3,
        "Growth/Forge/Artifact/3D-TryOn must rasterize procedural icon & turntable textures (got {})",
        item_ui.icon_cache.len()
    );
}
