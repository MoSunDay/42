//! End-to-end acceptance tests for XianTier `xianmeng-cli` star selection (`--star`, `challenge offer|start|records`, `schema`).

use clap::Parser;
use game_data::{ChallengeStar, GameData};
use game_server::net::{GatewayConfig, RunningGateway};
use serde_json::Value;
use xianmeng_cli::{
    execute_cli, parse_challenge_kind, parse_challenge_star, CliArgs, CliExitCode, CliOutput,
};

async fn run_argv(argv: &[&str]) -> CliOutput {
    let args = CliArgs::try_parse_from(argv).expect("parse cli argv");
    let out = execute_cli(args).await;
    let line = out.to_single_line_json();
    assert!(!line.contains('\n'), "CLI output must stay single-line JSON");
    let _: Value = serde_json::from_str(&line).expect("valid JSON envelope");
    out
}

#[test]
fn star_and_kind_parsers_cover_all_aliases_and_reject_out_of_bounds() {
    let cases = [
        ("1", ChallengeStar::Star1WuMinus),
        ("1★", ChallengeStar::Star1WuMinus),
        ("wu-", ChallengeStar::Star1WuMinus),
        ("戊-", ChallengeStar::Star1WuMinus),
        ("2", ChallengeStar::Star2Wu),
        ("wu", ChallengeStar::Star2Wu),
        ("3", ChallengeStar::Star3Ding),
        ("ding", ChallengeStar::Star3Ding),
        ("4", ChallengeStar::Star4Bing),
        ("bing", ChallengeStar::Star4Bing),
        ("5", ChallengeStar::Star5Yi),
        ("yi", ChallengeStar::Star5Yi),
        ("6", ChallengeStar::Star6Jia),
        ("jia", ChallengeStar::Star6Jia),
        ("7", ChallengeStar::Star7JiaPlus),
        ("7★", ChallengeStar::Star7JiaPlus),
        ("jia+", ChallengeStar::Star7JiaPlus),
        ("甲+", ChallengeStar::Star7JiaPlus),
    ];
    for (token, expected) in cases {
        assert_eq!(parse_challenge_star(token).unwrap(), expected, "token={token}");
    }
    for bad in ["0", "8", "9", "sss", ""] {
        assert!(parse_challenge_star(bad).is_err(), "expected error for '{bad}'");
    }
    for alias in [
        "star_mansion",
        "hexagram_trial",
        "five_peaks_purge",
        "taixu_labyrinth",
        "nine_heavens_tower",
        "dao_sparring",
        "pet_realm_hourly_boss",
    ] {
        assert!(parse_challenge_kind(alias).is_ok(), "kind={alias}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn schema_offer_start_records_and_playbooks_work_end_to_end_with_star_flag() {
    // 1. `xianmeng schema` exposes challenge subcommands + `--star` contract
    let schema_out = run_argv(&["xianmeng-cli", "schema"]).await;
    assert_eq!(schema_out.exit_code, CliExitCode::Ok as i32);
    let schema = schema_out.data.expect("schema payload");
    let cmds = schema["commands"].as_array().expect("commands array");
    for req in ["challenge.offer", "challenge.start", "challenge.records"] {
        assert!(
            cmds.iter().any(|v| v.as_str() == Some(req)),
            "schema missing command '{req}'"
        );
    }
    assert_eq!(schema["challenge_star_option"]["flag"].as_str(), Some("--star"));
    let supported = schema["challenge_star_option"]["supported_commands"]
        .as_array()
        .expect("supported_commands");
    assert!(supported.len() >= 6);

    // 2. Live gateway E2E
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    gw.state.daily.set_override_day(Some(912));
    let data = GameData::load_embedded().expect("game data");
    gw.state.challenges.spawn_wave(&data, 1);
    let server = gw.local_addr.to_string();

    let sess_file = std::env::temp_dir().join(format!("xianmeng_star_cli_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&sess_file);
    let sess = sess_file.to_string_lossy().to_string();

    assert_eq!(
        run_argv(&[
            "xianmeng-cli", "--server", &server, "--session-file", &sess,
            "auth", "register", "--username", "star_cli_u1", "--password", "pw",
        ]).await.exit_code,
        0
    );
    assert_eq!(
        run_argv(&[
            "xianmeng-cli", "--session-file", &sess,
            "auth", "create-char", "--name", "星级剑使", "--class", "tianjian",
        ]).await.exit_code,
        0
    );

    // 3. `challenge offer --kind star_mansion --map M02` returns 7 tiers + multipliers
    let offer_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "challenge", "offer", "--kind", "star_mansion", "--map", "M02",
    ]).await;
    assert_eq!(offer_out.exit_code, 0, "offer err: {:?}", offer_out.error);
    let offer = offer_out.data.expect("offer data");
    let opts = offer["options"].as_array().expect("7 star options");
    assert_eq!(opts.len(), 7);
    assert_eq!(opts[0]["star"].as_u64(), Some(1));
    assert_eq!(opts[0]["gem_level"].as_u64(), Some(0));
    assert_eq!(opts[6]["star"].as_u64(), Some(7));
    assert_eq!(opts[6]["burn_active"].as_bool(), Some(true));
    assert!(
        opts[6]["silver_mult_bps"].as_u64().unwrap() > opts[0]["silver_mult_bps"].as_u64().unwrap()
    );

    // 4. Invalid `--star` rejected cleanly with exit_code = 2
    let bad_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "challenge", "start", "--kind", "dao_sparring", "--star", "99",
    ]).await;
    assert_eq!(bad_out.exit_code, CliExitCode::BusinessRejected as i32);

    // 5. `challenge start --kind dao_sparring --star wu-` clears cleanly & persists record
    let start_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "challenge", "start", "--kind", "dao_sparring", "--star", "wu-",
    ]).await;
    assert_eq!(start_out.exit_code, 0, "start err: {:?}", start_out.error);
    assert_eq!(start_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let rec_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "challenge", "records",
    ]).await;
    assert_eq!(rec_out.exit_code, 0, "records err: {:?}", rec_out.error);
    let recs = rec_out.data.unwrap()["records"].as_array().cloned().unwrap_or_default();
    assert!(
        recs.iter().any(|r| r["kind"] == "dao_sparring" && r["highest_cleared_star"] == 1),
        "expected dao_sparring 1★ clear record in {recs:?}"
    );

    // 6. All challenge playbooks honor `--star` cleanly (`tower`, `spar`, `five-peaks-purge`, `taixu-labyrinth`, `hunt`)
    let tower_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "auto", "tower", "--star", "1", "--max-secs", "15",
    ]).await;
    assert_eq!(tower_out.exit_code, 0, "tower err: {:?}", tower_out.error);
    assert_eq!(tower_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let spar_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "auto", "spar", "--star", "wu-", "--max-secs", "15",
    ]).await;
    assert_eq!(spar_out.exit_code, 0, "spar err: {:?}", spar_out.error);
    assert_eq!(spar_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let fp_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "auto", "five-peaks-purge", "--star", "1", "--max-secs", "15",
    ]).await;
    assert!(matches!(fp_out.exit_code, 0 | 3), "five-peaks err: {:?}", fp_out.error);
    assert_eq!(fp_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let taixu_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "auto", "taixu-labyrinth", "--star", "wu-", "--max-secs", "15",
    ]).await;
    assert!(matches!(taixu_out.exit_code, 0 | 3), "taixu err: {:?}", taixu_out.error);
    assert_eq!(taixu_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let hunt_out = run_argv(&[
        "xianmeng-cli", "--session-file", &sess,
        "auto", "hunt", "--mode", "star_mansions", "--maps", "M02", "--star", "1", "--max-wait", "10",
    ]).await;
    assert!(matches!(hunt_out.exit_code, 0 | 3), "hunt err: {:?}", hunt_out.error);
    assert_eq!(hunt_out.data.as_ref().unwrap()["star"].as_u64(), Some(1));

    let _ = std::fs::remove_file(&sess_file);
}
