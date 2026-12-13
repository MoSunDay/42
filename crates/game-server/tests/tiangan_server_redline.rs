//! Regression gate guaranteeing Tiangan 5-tier Grade (`甲/乙/丙/丁/戊`) across
//! `game-core` and `game-server` DB starter inserts, market error copy, and user-facing strings.

use std::path::Path;

use game_core::TradeCheckInput;
use game_data::{ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::market::{assert_item_tradeable, assert_pet_tradeable};

#[test]
fn starter_character_persists_tiangan_grades_and_market_errors_use_zh_titles() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let acc = AuthCharService::register(&db, "tiangan_starter", "pw").unwrap();
    let (cid, _snap) =
        AuthCharService::create_character(&db, &data, acc, "天干试炼者", ClassId::Tianjian)
            .unwrap();

    // Verify zero legacy 'C'/'B'/'A'/'S'/'D' strings inserted for new character assets
    db.with_conn(|conn| {
        for (tbl, col) in [
            ("items_equipment", "grade"),
            ("character_artifacts", "grade"),
            ("character_pets", "grade"),
        ] {
            let legacy: i64 = conn.query_row(
                &format!(
                    "SELECT COUNT(1) FROM {tbl} WHERE owner_char_id = ?1 AND {col} IN ('D','C','B','A','S')"
                ),
                [cid as i64],
                |r| r.get(0),
            )?;
            assert_eq!(legacy, 0, "table {tbl} must persist canonical Tiangan grade, not legacy S/A/B/C/D");
        }
        Ok(())
    })
    .unwrap();

    // Market redline error copy uses 「戊品」/「丁品」 rather than "低于 A 级"
    let err_wu = assert_pet_tradeable(Grade::Wu, false).unwrap_err().to_string();
    assert!(err_wu.contains("戊品") && !err_wu.contains("A 级"), "got: {err_wu}");
    let err_ding = assert_item_tradeable(
        &data,
        "eq_weapon_qingfeng_sword",
        TradeCheckInput::instance(Grade::Ding, false, false, true),
    )
    .unwrap_err()
    .to_string();
    assert!(err_ding.contains("丁品") && !err_ding.contains("A 级"), "got: {err_ding}");
}

#[test]
fn game_core_and_game_server_src_have_zero_user_facing_sabcd_grade_leaks() {
    let forbidden = [
        "S级", "A级", "B级", "C级", "D级",
        "S 级", "A 级", "B 级", "C 级", "D 级",
        "S品", "A品", "B品", "C品", "D品",
        "{:?}级", "{:?} 级", "{grade:?}级",
    ];
    let server_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let core_src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("game-core/src");

    fn scan(dir: &Path, forbidden: &[&str], count: &mut usize) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path, forbidden, count);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            *count += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (idx, line) in text.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                for pat in forbidden {
                    assert!(
                        !line.contains(pat),
                        "{}:{} still contains user-facing legacy grade text '{pat}': {trimmed}",
                        path.display(),
                        idx + 1
                    );
                }
            }
        }
    }

    let mut scanned = 0usize;
    scan(&server_src, &forbidden, &mut scanned);
    scan(&core_src, &forbidden, &mut scanned);
    assert!(scanned >= 40, "expected >= 40 source files scanned, got {scanned}");
}
