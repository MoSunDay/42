use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::battle::{BattleEngine, BattleInitState, BattleRecorder, BattleReplay};
use game_data::GameData;
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::oracle::{
    OracleHttpConfig, OracleHttpServer, OraclePerspective, OracleReplayRequest, OracleTurnAnalysis,
    OracleTurnRequest, ReplayCoachConfig, ReplayCoachReport, TacticalOracle,
};
use xianarena::search::NeuralGuidanceContext;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn build_replay_with_deliberate_blunder(data: &GameData, seed: u64) -> BattleReplay {
    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::PotentialLv8);
    let specs_b = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::PotentialLv8);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                .expect("hero A")
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 100 + slot as u64,
            )
            .expect("hero B")
            .unit_init,
        );
    }
    let mut init = BattleInitState::new(
        26_100,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = 5;
    let mut rec = BattleRecorder::new(init, data).expect("recorder");
    let strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);

    for turn_idx in 0..4 {
        if rec.engine().is_finished() {
            break;
        }
        if turn_idx == 1 {
            // Deliberate Turn-2 blunder: entire TeamA passively defends into full enemy burst!
            for slot in 0..10u8 {
                let u = UnitRef {
                    side: BattleSide::TeamA,
                    slot,
                };
                if rec.engine().unit(u).is_some_and(|x| x.alive) {
                    let _ = rec.submit_command(u, TurnCommand::Defend);
                }
            }
        } else {
            let pa = TeamDecisionPlanner::decide_team_turn_with_strategy(
                rec.engine(),
                data,
                BattleSide::TeamA,
                &strat,
            );
            for (u, a) in pa.decisions {
                let _ = rec.submit_command(u, a.command);
            }
        }
        let pb = TeamDecisionPlanner::decide_team_turn_with_strategy(
            rec.engine(),
            data,
            BattleSide::TeamB,
            &strat,
        );
        for (u, a) in pb.decisions {
            let _ = rec.submit_command(u, a.command);
        }
        if rec.resolve_turn(data).is_err() {
            break;
        }
    }
    rec.finalize()
}

fn http_request(addr: std::net::SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).expect("connect oracle http");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).expect("write http req");
    let mut resp = String::new();
    stream.read_to_string(&mut resp).expect("read http resp");
    let (head, payload) = resp.split_once("\r\n\r\n").expect("http split");
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, payload.to_string())
}

#[test]
fn tactical_oracle_single_turn_replay_coach_and_http_api_work_end_to_end() {
    let data = Arc::new(GameData::load_embedded().expect("GameData"));
    let model_path = workspace_root().join("data/models/deploy_v1/combat_model_int8.xamodel");
    assert!(model_path.exists(), "missing deploy_v1 INT8 model");
    let guidance = Arc::new(
        NeuralGuidanceContext::from_model_path(&model_path, &data).expect("oracle guidance"),
    );

    let replay = build_replay_with_deliberate_blunder(&data, 2026_2626);
    let eng = BattleEngine::new(replay.init_state.clone(), &data).expect("init engine");
    let snapshot = eng.snapshot();
    let sims = if cfg!(debug_assertions) { 16 } else { 48 };

    // 1. Single-turn Oracle on BattleSnapshot (BOTH Omniscient & FogOfWar!)
    let turn_omni = TacticalOracle::analyze_snapshot(
        &snapshot,
        &data,
        &guidance,
        BattleSide::TeamA,
        OraclePerspective::Omniscient,
        sims,
        2026_2601,
    )
    .expect("omni snapshot oracle");
    assert!(
        !turn_omni.top_plans.is_empty() && turn_omni.top_plans.len() <= 3,
        "must emit Top-1..3 plans"
    );
    assert!((0.0..=1.0).contains(&turn_omni.current_win_prob));
    assert!(!turn_omni.attention_highlights.is_empty());
    assert!(turn_omni.render_markdown().contains("当下最优解"));

    let turn_fog = TacticalOracle::analyze_snapshot(
        &snapshot,
        &data,
        &guidance,
        BattleSide::TeamA,
        OraclePerspective::FogOfWar,
        sims,
        2026_2602,
    )
    .expect("fog snapshot oracle");
    assert!(!turn_fog.top_plans.is_empty());

    // 2. Full-battle Replay Coach + JSON/MD/HTML export + Blunder detection
    let coach_cfg = ReplayCoachConfig {
        focus_side: BattleSide::TeamA,
        perspective: OraclePerspective::Omniscient,
        simulations_per_turn: sims,
        blunder_threshold_pct: 5.0,
        seed: 2026_2603,
    };
    let coach = TacticalOracle::analyze_replay(&replay, &data, &guidance, &coach_cfg)
        .expect("replay coach");
    assert_eq!(coach.turns.len(), replay.turn_commands.len());
    assert_eq!(coach.win_prob_curve.len(), coach.turns.len());
    // Deliberate Turn-2 passive Defend must score strictly worse than Optimal (`ΔV < 0`)
    assert!(
        coach.turns[1].delta_v_pct < -1.0,
        "Turn-2 passive Defend blunder must register negative ΔV, got {}",
        coach.turns[1].delta_v_pct
    );

    let tmp_dir = std::env::temp_dir().join("xianarena_test_oracle_coach");
    let _ = fs::remove_dir_all(&tmp_dir);
    let bundle = coach.write_bundle(&tmp_dir).expect("write coach bundle");
    assert!(bundle.json_path.exists());
    assert!(bundle.md_path.exists());
    assert!(bundle.html_path.exists());
    let html = fs::read_to_string(&bundle.html_path).expect("read html");
    assert!(html.contains("<svg") && html.contains("胜率波动曲线"));
    let _ = fs::remove_dir_all(&tmp_dir);

    // 3. Live pure-Rust HTTP/1.1 API server roundtrip on ephemeral port 127.0.0.1:0
    let server = OracleHttpServer::spawn(
        Arc::clone(&data),
        Arc::clone(&guidance),
        OracleHttpConfig {
            bind_addr: "127.0.0.1:0".into(),
            model_label: "deploy_v1_int8".into(),
        },
    )
    .expect("spawn oracle http");

    let (st_h, body_h) = http_request(server.local_addr, "GET", "/health", "");
    assert_eq!(st_h, 200);
    assert!(body_h.contains("xianarena-tactical-oracle"));

    let turn_req = serde_json::to_string(&OracleTurnRequest {
        snapshot: snapshot.clone(),
        side: BattleSide::TeamA,
        perspective: OraclePerspective::Omniscient,
        simulations: sims,
        seed: 2026_2604,
    })
    .unwrap();
    let (st_t, body_t) = http_request(server.local_addr, "POST", "/api/oracle/analyze-turn", &turn_req);
    assert_eq!(st_t, 200, "analyze-turn failed: {body_t}");
    let parsed_turn: OracleTurnAnalysis = serde_json::from_str(&body_t).expect("parse turn json");
    assert!(!parsed_turn.top_plans.is_empty());

    let rep_req = serde_json::to_string(&OracleReplayRequest {
        replay: replay.clone(),
        side: BattleSide::TeamA,
        perspective: OraclePerspective::Omniscient,
        simulations_per_turn: sims,
        blunder_threshold_pct: 8.0,
        seed: 2026_2605,
    })
    .unwrap();
    let (st_r, body_r) =
        http_request(server.local_addr, "POST", "/api/oracle/analyze-replay", &rep_req);
    assert_eq!(st_r, 200, "analyze-replay failed: {body_r}");
    let parsed_rep: ReplayCoachReport = serde_json::from_str(&body_r).expect("parse replay json");
    assert_eq!(parsed_rep.total_turns as usize, replay.turn_commands.len());

    let (st_html, body_html) = http_request(
        server.local_addr,
        "POST",
        "/api/oracle/analyze-replay-html",
        &rep_req,
    );
    assert_eq!(st_html, 200);
    assert!(body_html.contains("<!DOCTYPE html>") && body_html.contains("<svg"));

    server.shutdown();
}
