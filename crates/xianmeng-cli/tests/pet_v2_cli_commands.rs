//! Verification for TODO #16 (`xianmeng-cli`): Pet System v2 atomic subcommands.

use clap::Parser;
use xianmeng_cli::cli::PetAction;
use xianmeng_cli::{execute_cli, CliArgs, CliCommand, CliExitCode};

#[test]
fn cli_parses_all_five_pet_v2_atomic_subcommands() {
    let fuse = CliArgs::try_parse_from([
        "xianmeng-cli", "pet", "fuse", "--main-pet-id", "11", "--sub-pet-id", "22",
    ])
    .expect("parse pet fuse");
    assert!(matches!(
        fuse.command,
        CliCommand::Pet { action: PetAction::Fuse { main_pet_id: 11, sub_pet_id: 22 } }
    ));

    let pill = CliArgs::try_parse_from(["xianmeng-cli", "pet", "upgrade-pill", "--pet-id", "11"])
        .expect("parse pet upgrade-pill");
    assert!(matches!(
        pill.command,
        CliCommand::Pet { action: PetAction::UpgradePill { pet_id: 11 } }
    ));

    let book = CliArgs::try_parse_from([
        "xianmeng-cli", "pet", "learn-book", "--pet-id", "11", "--skill-id", "p_lifesteal_low",
    ])
    .expect("parse pet learn-book");
    assert!(matches!(
        book.command,
        CliCommand::Pet { action: PetAction::LearnBook { pet_id: 11, .. } }
    ));

    let burn = CliArgs::try_parse_from(["xianmeng-cli", "pet", "burn", "--pet-id", "11", "--confirm"])
        .expect("parse pet burn --confirm");
    assert!(matches!(
        burn.command,
        CliCommand::Pet { action: PetAction::Burn { pet_id: 11, confirm: true } }
    ));

    let rel = CliArgs::try_parse_from(["xianmeng-cli", "pet", "release", "--pet-id", "11"])
        .expect("parse pet release");
    assert!(matches!(
        rel.command,
        CliCommand::Pet { action: PetAction::Release { pet_id: 11 } }
    ));
}

#[tokio::test]
async fn cli_pet_burn_without_confirm_flag_rejects_before_network() {
    let args = CliArgs::try_parse_from(["xianmeng-cli", "pet", "burn", "--pet-id", "11"])
        .expect("parse unconfirmed burn");
    let out = execute_cli(args).await;
    assert!(!out.ok);
    assert_eq!(out.exit_code, CliExitCode::BusinessRejected as i32);
    assert_eq!(out.cmd, "pet.burn");
}
