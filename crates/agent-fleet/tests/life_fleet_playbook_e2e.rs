//! Verification of `agent-fleet` XianLife 25%/25%/25%/25% balanced four-track division-of-labor
//! planner (1,000-agent distribution + scarcity nudging + live multi-agent commission/market E2E).

use agent_fleet::{
    assign_balanced_profession, plan_agent_life_cycle, summarize_fleet_life_plans, LifeFleetPolicy,
    ITEM_VIGOR_TALISMAN,
};
use game_data::ClassId;
use game_server::inventory::{grant_items, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, HeroAppearance, InventoryView, ItemContainer,
    ItemStackEntry, LifeCommand, LifeCommissionPayload, LifeCommissionView, LifeProfileView,
    LifeRankEntryView, LifeServerEvent, ServerMsg, WireCommissionStatus, WireLifeActionKind,
    WireLifeRankBadge, WireLifeSkillKind,
};

fn mock_snap(char_id: u64, silver: u64, stacks: Vec<ItemStackEntry>) -> CharSnapshot {
    CharSnapshot {
        char_id,
        name: format!("灵坊修士{char_id}"),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 8,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver,
        guild_id: Some(1),
        guild_name: Some("昆仑仙盟".into()),
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 0,
        pet_skill_books: Vec::new(),
        inventory: InventoryView {
            bag_capacity: 120,
            warehouse_capacity: 200,
            stacks,
            equip_uids: Vec::new(),
            artifact_uids: Vec::new(),
        },
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn thousand_agent_fleet_balances_four_tracks_25pct_and_nudges_on_scarcity() {
    // 1. Neutral market scarcity -> exact 250/250/250/250 balance across 1,000 agents
    let mut counts = [0usize; 4];
    for idx in 0..1000 {
        let track = assign_balanced_profession(idx, counts, [10_000, 10_000, 10_000, 10_000]);
        let ti = match track {
            WireLifeSkillKind::EquipForge => 0,
            WireLifeSkillKind::Alchemy => 1,
            WireLifeSkillKind::ArtifactCraft => 2,
            WireLifeSkillKind::BeastTaming => 3,
        };
        counts[ti] += 1;
    }
    assert_eq!(counts, [250, 250, 250, 250]);

    // 2. Alchemy market shortage (+25% scarcity) gently lifts Alchemy share within bounded band [22%, 28%]
    let mut tilted = [0usize; 4];
    for idx in 0..1000 {
        let track = assign_balanced_profession(idx, tilted, [10_000, 12_500, 10_000, 10_000]);
        let ti = match track {
            WireLifeSkillKind::EquipForge => 0,
            WireLifeSkillKind::Alchemy => 1,
            WireLifeSkillKind::ArtifactCraft => 2,
            WireLifeSkillKind::BeastTaming => 3,
        };
        tilted[ti] += 1;
    }
    assert!(tilted[1] > tilted[0], "scarce Alchemy track must receive gentle hiring boost: {tilted:?}");
    for c in tilted {
        assert!((220..=280).contains(&c), "track share {c}/1000 left [22%, 28%] band: {tilted:?}");
    }

    // 3. Planner emits crystallize-talisman, market listing, commission accept, and cross-track orders
    let policy = LifeFleetPolicy::default();
    let lb = vec![(
        WireLifeSkillKind::Alchemy,
        vec![LifeRankEntryView {
            rank: 1,
            char_id: 9001,
            char_name: "药王".into(),
            season_score: 5000,
            lifetime_score: 9000,
            total_crafts: 40,
            bonus_bps: 1500,
            badge: WireLifeRankBadge::GoldSovereign,
        }],
    )];
    let open_orders = vec![LifeCommissionView {
        commission_id: 77,
        client_char_id: 501,
        client_name: "买方".into(),
        target_crafter_char_id: None,
        profession: WireLifeSkillKind::Alchemy,
        action: WireLifeActionKind::BrewMedicine,
        payload: LifeCommissionPayload::BrewMedicine {
            recipe_id: "alchemy_heal_bing".into(),
        },
        fee_silver: 18_000,
        vigor_cost: 40,
        status: WireCommissionStatus::Open,
        expires_at_ms: 999_999_999,
        created_at_ms: 1000,
    }];

    let fighter_snap = mock_snap(
        101,
        120_000,
        vec![
            ItemStackEntry {
                item_def_id: ITEM_VIGOR_TALISMAN.into(),
                count: 2,
                bound: false,
                container: ItemContainer::Bag,
            },
            ItemStackEntry {
                item_def_id: "mat_spirit_herb_dew".into(),
                count: 4,
                bound: false,
                container: ItemContainer::Bag,
            },
        ],
    );
    let fighter_prof = LifeProfileView {
        profession: Some(WireLifeSkillKind::EquipForge),
        current_vigor: 850,
        ..LifeProfileView::default()
    };
    let alch_snap = mock_snap(102, 80_000, vec![]);
    let alch_prof = LifeProfileView {
        profession: Some(WireLifeSkillKind::Alchemy),
        current_vigor: 200,
        ..LifeProfileView::default()
    };

    let p1 = plan_agent_life_cycle(0, &fighter_snap, &fighter_prof, &open_orders, &lb, [1, 1, 1, 1], [10_000; 4], &policy);
    let p2 = plan_agent_life_cycle(1, &alch_snap, &alch_prof, &open_orders, &lb, [1, 1, 1, 1], [10_000; 4], &policy);

    assert!(p1.crystallized_talisman);
    assert!(p1.crafted_own_track);
    assert_eq!(p1.listed_market_stacks, 1);
    assert!(p1.posted_cross_track_commission);
    assert_eq!(p2.accepted_commission_id, Some(77));

    let summary = summarize_fleet_life_plans(&[p1, p2]);
    assert_eq!(summary.agents_evaluated, 2);
    assert_eq!(summary.total_talismans_crystallized, 1);
    assert_eq!(summary.total_commissions_posted, 2); // Both tracks cross-post to each other
    assert_eq!(summary.total_commissions_accepted, 1);
    assert_eq!(summary.total_market_listings, 1);
}

async fn login_and_create(addr: std::net::SocketAddr, user: &str, name: &str) -> (WsBinaryClient, CharSnapshot) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register { username: user.into(), password: "pw".into() }).await.unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id: ClassId::Tianjian }).await.unwrap();
    let snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, *snap)
}

#[tokio::test]
async fn live_four_track_fleet_loop_chooses_professions_crafts_and_settles_commission() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let policy = LifeFleetPolicy::default();

    let mut clients = Vec::new();
    let mut snaps = Vec::new();
    for (idx, (u, n)) in [
        ("fl_life_0", "神匠甲"),
        ("fl_life_1", "丹师乙"),
        ("fl_life_2", "天工丙"),
        ("fl_life_3", "御灵丁"),
    ]
    .into_iter()
    .enumerate()
    {
        let (mut ws, snap) = login_and_create(gw.local_addr, u, n).await;
        gw.state.db.with_immediate_tx(|tx| {
            tx.execute("UPDATE characters SET silver = 200000 WHERE char_id = ?1", [snap.char_id as i64])?;
            Ok(())
        }).unwrap();
        grant_items(
            &gw.state.db,
            &gw.state.data,
            snap.char_id,
            &[
                ItemGrant::new("mat_spirit_herb_dew", 6),
                ItemGrant::new("mat_salvage_dust", 60),
            ],
            "life_fleet_seed",
        ).unwrap();
        // Refresh profile
        ws.send_msg(&ClientMsg::Life(LifeCommand::QueryProfile)).await.unwrap();
        let prof = match ws.recv_msg().await.unwrap() {
            ServerMsg::Life(LifeServerEvent::ProfileSnapshot(p)) => p,
            other => panic!("expected ProfileSnapshot, got {other:?}"),
        };
        let mut counts = [0usize; 4];
        for slot in counts.iter_mut().take(idx) {
            *slot = 1;
        }
        let plan = plan_agent_life_cycle(idx, &snap, &prof, &[], &[], counts, [10_000; 4], &policy);
        assert!(plan.chose_profession);
        // Execute ChooseProfession on live server
        ws.send_msg(&plan.commands[0]).await.unwrap();
        let updated = match ws.recv_msg().await.unwrap() {
            ServerMsg::Life(LifeServerEvent::ProfileSnapshot(p)) => p,
            other => panic!("expected ProfileSnapshot after learn, got {other:?}"),
        };
        assert_eq!(updated.profession, Some(plan.assigned_track));
        clients.push(ws);
        snaps.push((snap.char_id, plan.assigned_track));
    }

    // All 4 tracks covered 1/1/1/1
    assert_eq!(snaps[0].1, WireLifeSkillKind::EquipForge);
    assert_eq!(snaps[1].1, WireLifeSkillKind::Alchemy);
    assert_eq!(snaps[2].1, WireLifeSkillKind::ArtifactCraft);
    assert_eq!(snaps[3].1, WireLifeSkillKind::BeastTaming);

    // EquipForge agent posts an Alchemy commission; Alchemy agent accepts & completes it live!
    clients[0]
        .send_msg(&ClientMsg::Life(LifeCommand::CreateCommission {
            target_crafter_char_id: Some(snaps[1].0),
            fee_silver: 18_000,
            payload: LifeCommissionPayload::BrewMedicine {
                recipe_id: "alchemy_heal_bing".into(),
            },
        }))
        .await
        .unwrap();
    let comm_id = match clients[0].recv_msg().await.unwrap() {
        ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => order.commission_id,
        other => panic!("expected CommissionUpdated, got {other:?}"),
    };

    clients[1]
        .send_msg(&ClientMsg::Life(LifeCommand::AcceptCommission {
            commission_id: comm_id,
        }))
        .await
        .unwrap();
    let mut saw_action = false;
    let mut saw_completed = false;
    for _ in 0..3 {
        match clients[1].recv_msg().await.unwrap() {
            ServerMsg::Life(LifeServerEvent::ActionResult { score_gained, .. }) => {
                assert!(score_gained > 0);
                saw_action = true;
            }
            ServerMsg::Life(LifeServerEvent::CommissionUpdated { order, .. }) => {
                assert_eq!(order.status, WireCommissionStatus::Completed);
                saw_completed = true;
            }
            _ => {}
        }
        if saw_action && saw_completed {
            break;
        }
    }
    assert!(saw_action && saw_completed, "expected both ActionResult and Completed CommissionUpdated");

    gw.shutdown();
}
