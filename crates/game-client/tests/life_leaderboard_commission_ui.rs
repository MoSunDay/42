use game_client::ui::life_state::{apply_life_server_msg, LifeClientState, LifeUiTab};
use game_client::ui::life_workbench::tab_leaderboard::compute_next_tier_hint;
use game_client::ui::life_workbench::{
    cached_client_life_spec, show_life_workbench_window, LifeWorkbenchSelection,
};
use game_client::ui::ui_item_tooltip::{build_item_tooltip_model, render_item_tooltip_body};
use game_data::{ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{now_unix_ms, params, Database};
use game_server::inventory::{tx_grant_items, ItemGrant};
use game_server::life_adapter::commission_tx::{
    accept_and_execute_commission_tx, create_commission_tx, query_commissions,
};
use game_server::life_adapter::leaderboard::{query_leaderboard, settle_and_publish_life_cycle};
use game_server::life_adapter::profession_tx::choose_profession_tx;
use game_server::life_adapter::profile::build_life_profile_view;
use shared_proto::{
    ClientMsg, LifeCommissionPayload, LifeServerEvent, ServerMsg, WireLifeSkillKind,
};

fn seed_char(db: &Database, data: &GameData, user: &str, name: &str, silver: i64, vigor: i64) -> u64 {
    let acc = AuthCharService::register(db, user, "pass_ok_123").unwrap();
    let (cid, _) = AuthCharService::create_character(db, data, acc, name, ClassId::Tianjian).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = ?1 WHERE char_id = ?2", params![silver, cid as i64])?;
        tx.execute(
            "INSERT OR REPLACE INTO character_life_profiles (
                char_id, profession, vigor, daily_vigor_gained, daily_vigor_day_key,
                daily_talisman_used, daily_talisman_day_key, season_score, lifetime_score,
                total_crafts, best_rank, last_respec_at, version, updated_at
             ) VALUES (?1, NULL, ?2, 0, 0, 0, 0, 0, 0, 0, NULL, NULL, 1, ?3)",
            params![cid as i64, vigor, now_unix_ms()],
        )?;
        Ok(())
    })
    .unwrap();
    cid
}

#[test]
fn dual_client_leaderboard_commission_ui_and_inscribed_equipment_tooltip_e2e() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let spec = cached_client_life_spec(&data);

    let client_cid = seed_char(&db, &data, "ui_client_53", "丹修金主", 300_000, 120);
    let master_cid = seed_char(&db, &data, "ui_master_53", "天锻至尊", 20_000, 900);
    choose_profession_tx(&db, &data, client_cid, WireLifeSkillKind::Alchemy).unwrap();
    choose_profession_tx(&db, &data, master_cid, WireLifeSkillKind::EquipForge).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE character_life_profiles SET season_score = 4000, lifetime_score = 4000, total_crafts = 40 WHERE char_id = ?1",
            params![master_cid as i64],
        )?;
        tx_grant_items(
            tx,
            &data,
            client_cid,
            &[
                ItemGrant::new("mat_baicao_cloud_silk", 180),
                ItemGrant::new("mat_qingqiu_spirit_wood", 120),
            ],
            "seed_53",
        )?;
        Ok(())
    })
    .unwrap();

    // 1. Settle & publish Cycle 1 so master_cid becomes published #1 GoldSovereign (+1500 bps) active for Cycle 2!
    let pub1 = settle_and_publish_life_cycle(&db, &data, 1, now_unix_ms()).unwrap();
    assert!(!pub1.already_rolled_over);
    let board = query_leaderboard(&db, &data, WireLifeSkillKind::EquipForge, 1, 20, Some(client_cid), 2).unwrap();
    assert_eq!(board.published_epoch, Some(1));
    assert_eq!(board.published_entries[0].char_id, master_cid);
    let hint = compute_next_tier_hint(spec, Some(15), 800, 1_000);
    assert!(hint.contains("前进 5 名"));

    let mut client_ui = LifeClientState {
        workbench_open: true,
        active_tab: LifeUiTab::Leaderboard,
        ..LifeClientState::default()
    };
    apply_life_server_msg(
        &mut client_ui,
        &ServerMsg::Life(LifeServerEvent::ProfileSnapshot(
            build_life_profile_view(&db, &data, client_cid).unwrap(),
        )),
    );
    apply_life_server_msg(
        &mut client_ui,
        &ServerMsg::Life(LifeServerEvent::LeaderboardPage(board)),
    );

    // 2. Client issues targeted commission -> Master sees it in Crafter Hall & settles until Yi/Jia!
    let mut inscribed_uid = None;
    for attempt in 0..60_u64 {
        db.with_immediate_tx(|tx| {
            tx.execute("UPDATE character_life_profiles SET vigor = 900 WHERE char_id = ?1", params![master_cid as i64])?;
            tx.execute("UPDATE characters SET silver = 500000 WHERE char_id = ?1", params![client_cid as i64])?;
            Ok(())
        })
        .unwrap();
        let ord = create_commission_tx(
            &db,
            &data,
            client_cid,
            Some(master_cid),
            10_000,
            LifeCommissionPayload::ForgeEquip {
                recipe_id: "forge_equip_standard".into(),
                appearance_id: "app_armor_qingyun_robe".into(),
            },
        )
        .unwrap();
        let settled = accept_and_execute_commission_tx(&db, &data, master_cid, ord.commission_id, 9_000 + attempt).unwrap();
        if matches!(settled.action_result.result_grade, Some(Grade::Yi | Grade::Jia)) {
            inscribed_uid = settled.action_result.created_uid;
            break;
        }
    }
    let eq_uid = inscribed_uid.expect("master should forge Yi/Jia via commission");

    // 3. Render both Leaderboard & Commission tabs for Client and Master in egui (1280x720).
    let client_snap = AuthCharService::build_char_snapshot(&db, &data, client_cid).unwrap();
    let master_snap = AuthCharService::build_char_snapshot(&db, &data, master_cid).unwrap();
    let orders = query_commissions(&db, client_cid, None, true).unwrap();
    apply_life_server_msg(
        &mut client_ui,
        &ServerMsg::Life(LifeServerEvent::CommissionList { orders }),
    );

    let ctx = egui::Context::default();
    let mut sel = LifeWorkbenchSelection::default();
    let mut outbound: Vec<ClientMsg> = Vec::new();
    for tab in [LifeUiTab::Leaderboard, LifeUiTab::Commissions] {
        client_ui.active_tab = tab;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show_life_workbench_window(ui.ctx(), &mut client_ui, &mut sel, &client_snap, &data, &mut outbound);
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }

    // Master crafter hall view
    let mut master_ui = LifeClientState {
        workbench_open: true,
        active_tab: LifeUiTab::Commissions,
        ..LifeClientState::default()
    };
    apply_life_server_msg(
        &mut master_ui,
        &ServerMsg::Life(LifeServerEvent::ProfileSnapshot(
            build_life_profile_view(&db, &data, master_cid).unwrap(),
        )),
    );
    sel.commission_crafter_mode = true;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        show_life_workbench_window(ui.ctx(), &mut master_ui, &mut sel, &master_snap, &data, &mut outbound);
    });
    out.textures_delta.clear();
    assert!(!out.shapes.is_empty());

    // 4. Verify client's received Yi/Jia equipment renders 【金印·魁首 · 天锻至尊 亲铸】 in tooltip!
    let eq = client_snap.equipment.iter().find(|e| e.item_id == eq_uid).expect("client owns commissioned eq");
    let def = data.items.for_equipment_appearance(&eq.appearance_id).expect("equip def");
    let model = build_item_tooltip_model(def, Some(&client_snap), &data, Some(eq.grade), Some(!eq.tradable), Some(eq_uid));
    assert_eq!(model.crafter_inscription.as_deref(), Some("【金印·魁首 · 天锻至尊 亲铸】"));

    let mut show_id = false;
    let mut intents = Vec::new();
    let input2 = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut out2 = ctx.run_ui(input2, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            render_item_tooltip_body(ui, &model, def, None, None, false, &mut show_id, &mut intents);
        });
    });
    out2.textures_delta.clear();
    assert!(!out2.shapes.is_empty());
}
