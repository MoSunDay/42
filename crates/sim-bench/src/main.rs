//! CLI entrypoint for `sim-bench`: runs pure-Rust Monte Carlo combat & economy simulations
//! and outputs readable Markdown or JSON reports.

use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use game_data::GameData;
use sim_bench::{
    format_life_skill_bench_markdown, format_markdown_report, format_party_balance_markdown,
    format_pet_realm_bench_markdown, run_full_benchmark, run_life_skill_full_benchmark,
    run_pet_realm_full_benchmark,
    run_party_effect_balance_sim, EconomySimConfig,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Markdown,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "sim-bench",
    about = "《仙盟斩道》纯 Rust 战斗平衡与多周期经济消耗蒙特卡洛模拟器"
)]
struct Args {
    /// Number of 5v5 battles to simulate per gear tier (Safe Lv6 & Potential Lv8).
    #[arg(long, default_value_t = 10_000)]
    battles_per_tier: usize,

    /// Number of active players in the multi-epoch economy simulation.
    #[arg(long, default_value_t = 500)]
    players: usize,

    /// Number of guilds in the multi-epoch economy simulation.
    #[arg(long, default_value_t = 10)]
    guilds: usize,

    /// Number of full 7-day war epochs to simulate.
    #[arg(long, default_value_t = 10)]
    epochs: usize,

    /// Deterministic base PRNG seed.
    #[arg(long, default_value_t = 2026_49)]
    seed: u64,

    /// Output format: `markdown` or `json`.
    #[arg(long, value_enum, default_value_t = OutputFormat::Markdown)]
    format: OutputFormat,

    /// Optional path to write the generated report (prints to stdout when omitted).
    #[arg(long)]
    out: Option<PathBuf>,

    /// Run the 5-member Party 5-Effect Round-Robin balance benchmark instead of the default suite.
    #[arg(long, default_value_t = false)]
    party_balance: bool,

    /// Number of battles per archetype pair when `--party-balance` is enabled (15 pairs total).
    #[arg(long, default_value_t = 500)]
    party_matches_per_pair: usize,

    /// Run the XianLife 10,000-trial 4-track anti-monopoly & 10-epoch economy stability suite.
    #[arg(long, default_value_t = false)]
    life_skill: bool,

    /// Run the Pet Progression Realm (L01) 10k hidden + 2k hourly guardian + 10-epoch economy suite.
    #[arg(long, default_value_t = false)]
    pet_realm: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let data = GameData::load_embedded()?;

    if args.pet_realm {
        let rep = run_pet_realm_full_benchmark(
            &data,
            10_000,
            2_000,
            300,
            1_000,
            args.epochs,
            args.seed,
        );
        let rendered = match args.format {
            OutputFormat::Markdown => format_pet_realm_bench_markdown(&rep),
            OutputFormat::Json => serde_json::to_string_pretty(&rep)?,
        };
        if let Some(path) = args.out {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&path, rendered)?;
        } else {
            println!("{rendered}");
        }
        if !rep.all_gates_passed {
            return Err(format!("Pet Realm calibration gates failed: {:?}", rep.gate_failures).into());
        }
        return Ok(());
    }

    if args.life_skill {
        let rep = run_life_skill_full_benchmark(&data, args.battles_per_tier, 1_000, args.epochs, args.seed);
        let rendered = match args.format {
            OutputFormat::Markdown => format_life_skill_bench_markdown(&rep),
            OutputFormat::Json => serde_json::to_string_pretty(&rep)?,
        };
        if let Some(path) = args.out {
            std::fs::write(&path, rendered)?;
        } else {
            println!("{rendered}");
        }
        if !rep.gate_failures.is_empty() {
            return Err(format!("XianLife anti-monopoly gates failed: {:?}", rep.gate_failures).into());
        }
        return Ok(());
    }

    if args.party_balance {
        let rep = run_party_effect_balance_sim(&data, args.party_matches_per_pair, args.seed);
        let rendered = match args.format {
            OutputFormat::Markdown => format_party_balance_markdown(&rep),
            OutputFormat::Json => serde_json::to_string_pretty(&rep)?,
        };
        if let Some(out_path) = args.out {
            if let Some(parent) = out_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&out_path, &rendered)?;
        } else {
            println!("{rendered}");
        }
        return Ok(());
    }

    let econ_cfg = EconomySimConfig {
        players: args.players,
        guilds: args.guilds,
        epochs: args.epochs,
        seed: args.seed,
    };

    let report = run_full_benchmark(&data, args.battles_per_tier, &econ_cfg, args.seed);

    let rendered = match args.format {
        OutputFormat::Markdown => format_markdown_report(&report),
        OutputFormat::Json => serde_json::to_string_pretty(&report)?,
    };

    if let Some(out_path) = args.out {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(&out_path, &rendered)?;
        eprintln!(
            "sim-bench report written to {} (safe_lv6_pass={}, potential_lv8_pass={}, econ_healthy={})",
            out_path.display(),
            report.safe_lv6_combat.balanced_45_55_pass,
            report.potential_lv8_combat.balanced_45_55_pass,
            report.economy_10_epoch.healthy_no_runaway_inflation,
        );
    } else {
        println!("{rendered}");
    }

    Ok(())
}
