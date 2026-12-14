//! E2E verification for live `LifeServerEvent::VigorChanged` push, `LifeCommand::QueryProfile`
//! reconnect parity, and PVP quick-retreat / win-trade reporting into `BusinessAnticheatGuard`.

use game_data::ClassId;
use game_server::life_adapter::battle_vigor::{
    apply_battle_vigor_settlement, drain_suspicious_vigor_signals, BattleVigorBatch,
};
use game_server::life_adapter::profile::build_life_profile_view;
use game_server::net::gateway::anticheat_hooks::BusinessAnticheatGuard;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, ClientMsg, LifeCommand, LifeServerEvent, ServerMsg, TurnCommand,
};
use xian_shield_wire::{ShieldClientKind, ShieldPolicyMode};
use xianlife::ports::BattleKind;

#[tokio::test]
async fn ws_live_vigor_push_profile_sync_and_win_trade_anticheat_reporting() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start ephemeral gateway");

    let mut c = WsBinaryClient::connect(gw.local_addr).await.expect("connect");
    c.send_msg(&ClientMsg::Login {
        username: "vigor_sync_hero".into(),
        password: "pass_ok_123".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

    c.send_msg(&ClientMsg::CreateChar {
        name: "精力仙尊".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let char_id = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    // 1. QueryProfile opts client into live `VigorChanged` pushes and verifies starter vigor = 120
    c.send_msg(&ClientMsg::Life(LifeCommand::QueryProfile)).await.unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::Life(LifeServerEvent::ProfileSnapshot(p)) => {
            assert_eq!(p.current_vigor, 120);
            assert_eq!(p.max_vigor, 1000);
            assert_eq!(p.daily_talisman_limit, 5);
        }
        other => panic!("expected ProfileSnapshot, got {other:?}"),
    }

    // 2. Enter M01 and start interactive sparring battle, retreat turn 1 -> defeat vigor penalty (-12)
    c.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    let _ = c.recv_msg().await.unwrap(); // MapSnapshot

    c.send_msg(&ClientMsg::Activity(ActivityCommand::StartInteractiveBattle {
        encounter: "dao_sparring".into(),
    }))
    .await
    .unwrap();
    let battle = match c.recv_msg().await.unwrap() {
        ServerMsg::BattleStart(b) => b,
        other => panic!("expected BattleStart, got {other:?}"),
    };
    c.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: battle.battle_id,
        turn: battle.turn,
        char_cmd: TurnCommand::Retreat,
        pet_cmd: None,
    })
    .await
    .unwrap();

    let mut saw_end_summary = false;
    let mut saw_vigor_push = false;
    for _ in 0..4 {
        match c.recv_msg().await.unwrap() {
            ServerMsg::TurnResolution { .. } => {}
            ServerMsg::BattleEnd { rewards_summary, .. } => {
                saw_end_summary = rewards_summary.iter().any(|s| s.contains("精力 -12"));
            }
            ServerMsg::Life(LifeServerEvent::VigorChanged {
                delta,
                current_vigor,
                max_vigor,
                ..
            }) => {
                assert_eq!(delta, -12);
                assert_eq!(current_vigor, 108);
                assert_eq!(max_vigor, 1000);
                saw_vigor_push = true;
                break;
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }
    assert!(saw_end_summary, "BattleEnd summary must report vigor loss");
    assert!(saw_vigor_push, "subscribed client must receive live VigorChanged frame");

    // 3. Verify QueryProfile & direct DB profile view match 108/1000 identically
    c.send_msg(&ClientMsg::Life(LifeCommand::QueryProfile)).await.unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::Life(LifeServerEvent::ProfileSnapshot(p)) => assert_eq!(p.current_vigor, 108),
        other => panic!("expected refreshed ProfileSnapshot, got {other:?}"),
    }
    let db_view = build_life_profile_view(&gw.state.db, &gw.state.data, char_id).expect("db view");
    assert_eq!(db_view.current_vigor, 108);

    // 4. Verify 1-turn PVP quick-retreat win-trade emits SuspiciousVigorSignal -> BusinessAnticheatGuard
    let _ = drain_suspicious_vigor_signals();
    let settled = apply_battle_vigor_settlement(
        &gw.state.db,
        &gw.state.data,
        &BattleVigorBatch {
            battle_id: 998_801,
            battle_kind: BattleKind::PvpWild,
            total_turns: 1,
            loser_retreated: true,
            winners: vec![char_id],
            losers: vec![],
        },
    )
    .expect("settle quick retreat pvp");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].outcome.actual_delta, 2);
    assert!(settled[0].outcome.suspicious_win_trade);

    let signals = drain_suspicious_vigor_signals();
    assert_eq!(signals.len(), 1);
    assert!(signals[0].quick_retreat);

    let guard = BusinessAnticheatGuard::new();
    let decision = guard.record_life_vigor_win_trade_suspect(
        101,
        signals[0].char_id,
        signals[0].battle_id,
        signals[0].opponent_char_id,
        signals[0].same_opp_wins_24h,
        signals[0].quick_retreat,
        1_797_000_000_000,
        ShieldPolicyMode::EnforceCli,
        ShieldClientKind::NativeClient,
    );
    assert!(!decision.audit_records.is_empty());
    assert_eq!(guard.total_audit_events(), 1);

    gw.shutdown();
}
