//! One-click deterministic exporter (`xianguide-export`) compiling `GameData`, `newbie_guide`,
//! and `XianLife` TOMLs into DynaReason `dynareason_game_rules_kb.jsonl`, 1,000+ zero-hallucination
//! `guide_cot_cli_sft.jsonl`, optional DB-mined `guide_hard_examples.jsonl`, and manifest JSON.

use std::collections::BTreeMap;
use std::fs::{create_dir_all, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use clap::Parser;
use game_data::GameData;
use game_server::db::Database;
use serde_json::json;
use xianguide::telemetry::compiler::{
    compile_full_rule_kb, compile_full_sft_corpus, mine_hard_examples, QuizErrorStat,
};
use xianguide::telemetry::{
    compute_game_data_sha256, contains_forbidden_pii, sha256_hex, validate_reasoning_sample,
    validate_rule_card,
};

#[derive(Debug, Parser)]
#[command(
    name = "xianguide-export",
    about = "Deterministic XianGuide DynaReason Rule-KB & CoT/CLI SFT dataset compiler"
)]
struct Args {
    /// Destination directory for JSONL & manifest artifacts.
    #[arg(long, default_value = "artifacts/xianguide_kb")]
    out_dir: PathBuf,
    /// Optional Turso/SQLite DB path to mine real player wrong-quiz / blunder hard examples.
    #[arg(long)]
    db: Option<PathBuf>,
    /// Minimum observed player error rate threshold for Hard-Example Mining.
    #[arg(long, default_value_t = 0.25)]
    min_error_rate: f32,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    create_dir_all(&args.out_dir)?;

    let data = GameData::load_embedded()?;
    let spec = &data.newbie_guide;
    let fp = compute_game_data_sha256(&data);

    let rule_cards = compile_full_rule_kb(&data, spec, &fp);
    for c in &rule_cards {
        validate_rule_card(c)?;
    }

    let sft_samples = compile_full_sft_corpus(&data, spec, &fp);
    for s in &sft_samples {
        validate_reasoning_sample(s)?;
    }

    let error_stats = match &args.db {
        Some(db_path) => collect_error_stats_from_db(db_path)?,
        None => Vec::new(),
    };
    let hard_examples = mine_hard_examples(&sft_samples, &error_stats, args.min_error_rate);

    let kb_path = args.out_dir.join("dynareason_game_rules_kb.jsonl");
    let sft_path = args.out_dir.join("guide_cot_cli_sft.jsonl");
    let hard_path = args.out_dir.join("guide_hard_examples.jsonl");

    let kb_sha = write_jsonl_checked(&kb_path, &rule_cards)?;
    let sft_sha = write_jsonl_checked(&sft_path, &sft_samples)?;
    let hard_sha = write_jsonl_checked(&hard_path, &hard_examples)?;

    let manifest = json!({
        "compiler": "xianguide-export",
        "schema_version": xianguide::telemetry::RULE_KB_SCHEMA_VERSION,
        "game_data_sha256": fp,
        "pii_verified_clean": true,
        "files": {
            "dynareason_game_rules_kb.jsonl": {
                "count": rule_cards.len(),
                "sha256": kb_sha,
            },
            "guide_cot_cli_sft.jsonl": {
                "count": sft_samples.len(),
                "sha256": sft_sha,
            },
            "guide_hard_examples.jsonl": {
                "count": hard_examples.len(),
                "sha256": hard_sha,
                "min_error_rate": args.min_error_rate,
                "source_db_loaded": args.db.is_some(),
            },
        }
    });
    let manifest_path = args.out_dir.join("kb_export_manifest.json");
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    println!(
        "xianguide-export OK: kb={} (sha={}) sft={} (sha={}) hard={} out={}",
        rule_cards.len(),
        &kb_sha[..12],
        sft_samples.len(),
        &sft_sha[..12],
        hard_examples.len(),
        args.out_dir.display()
    );
    Ok(())
}

fn write_jsonl_checked<T: serde::Serialize>(
    path: &Path,
    rows: &[T],
) -> Result<String, Box<dyn std::error::Error>> {
    let mut writer = BufWriter::new(File::create(path)?);
    let mut all_bytes = Vec::with_capacity(rows.len() * 256);
    for row in rows {
        let line = serde_json::to_string(row)?;
        if contains_forbidden_pii(&line) {
            return Err(format!("PII redline violation while exporting {}", path.display()).into());
        }
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        all_bytes.extend_from_slice(line.as_bytes());
        all_bytes.push(b'\n');
    }
    writer.flush()?;
    Ok(sha256_hex(&all_bytes))
}

fn collect_error_stats_from_db(db_path: &Path) -> Result<Vec<QuizErrorStat>, Box<dyn std::error::Error>> {
    let db = Database::open(db_path.to_str().ok_or("invalid db path")?)?;
    let stats = db.with_conn(|conn| {
        let mut by_step: BTreeMap<String, (Option<String>, u64, u64, f64, u64)> = BTreeMap::new();

        // 1. Quiz error telemetry from character_guide_step_logs
        let mut stmt = conn.prepare(
            "SELECT step_id, payload_json FROM character_guide_step_logs
             WHERE event_kind = 'quiz_submitted'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (step_id, payload_str) = row?;
            let val: serde_json::Value =
                serde_json::from_str(&payload_str).unwrap_or_else(|_| json!({}));
            let passed = val.get("passed").and_then(|v| v.as_bool()).unwrap_or(true);
            let quiz_id = val.get("quiz_id").and_then(|v| v.as_str()).map(ToString::to_string);
            let entry = by_step.entry(step_id).or_insert((quiz_id, 0, 0, 0.0, 0));
            entry.2 += 1;
            if !passed {
                entry.1 += 1;
            }
        }

        // 2. High-regret drill telemetry from ai_guide_combat_pairs
        let mut cstmt = conn.prepare(
            "SELECT COALESCE(drill_id, ''), AVG(regret_delta_v_pct), COUNT(*)
             FROM ai_guide_combat_pairs
             WHERE decision_grade IN ('mistake', 'blunder')
             GROUP BY drill_id",
        )?;
        let crows = cstmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, i64>(2)?))
        })?;
        for row in crows {
            let (drill_id, avg_regret, cnt) = row?;
            let mapped_step = match drill_id.as_str() {
                "drill_first_spar" => "ch1_04_first_spar",
                "drill_artifact_med" => "ch5_03_med_and_artifact_drill",
                "drill_formation_marks" => "ch6_03_formation_drill",
                "drill_graduation_5v5" => "ch8_02_graduation_5v5",
                _ => continue,
            };
            let entry = by_step
                .entry(mapped_step.to_string())
                .or_insert((None, cnt.max(0) as u64, cnt.max(0) as u64, 0.0, 0));
            entry.3 = avg_regret;
            entry.4 = cnt.max(0) as u64;
        }

        Ok(by_step
            .into_iter()
            .map(|(step_id, (quiz_id, wrong, total, avg_regret, _))| QuizErrorStat {
                step_id,
                quiz_id,
                wrong_count: wrong,
                total_attempts: total,
                avg_regret_pct: avg_regret as f32,
            })
            .collect::<Vec<_>>())
    })?;
    Ok(stats)
}
