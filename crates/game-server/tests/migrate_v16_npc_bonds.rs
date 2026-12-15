use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{Database, DbJournalMode};

fn unique_temp_db(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("xianbond_v16_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("xianbond.sqlite");
    (dir, db_path)
}

#[test]
fn v16_migration_persists_bonds_daily_talks_gifts_and_survives_restart() {
    let (dir, db_path) = unique_temp_db("persist");
    let data = GameData::load_embedded().unwrap();
    let day_1 = 20261215i64;
    let day_2 = 20261216i64;

    let cid = {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc).unwrap();
        let acc = AuthCharService::register(&db, "bond_v16_user", "pass_123456").unwrap();
        let (cid, _) = AuthCharService::create_character(&db, &data, acc, "结交测试", ClassId::Tianjian).unwrap();

        let b1 = db
            .record_daily_npc_talk(cid, day_1, "npc_m01_forge_master", "pk_challenge", 15)
            .unwrap();
        assert_eq!(b1.affinity, 15);
        assert_eq!(b1.talk_count_total, 1);

        let talked = db.list_daily_talked_npcs(cid, day_1).unwrap();
        assert_eq!(talked, vec!["npc_m01_forge_master".to_string()]);

        // Event settlement + PK win updates bond & grants silver
        let b2 = db
            .apply_npc_event_settlement(cid, day_1, "npc_m01_forge_master", 35, 600, Some(true))
            .unwrap();
        assert_eq!(b2.affinity, 50);
        assert_eq!(b2.pk_wins, 1);

        // Tea gift once per day works, second gift same day rejected
        let b3 = db
            .gift_npc_with_silver(cid, day_1, "npc_m01_forge_master", 100, 24)
            .unwrap();
        assert_eq!(b3.affinity, 74);
        assert!(db
            .gift_npc_with_silver(cid, day_1, "npc_m01_forge_master", 100, 24)
            .is_err());

        // Next day resets daily talks list
        assert!(db.list_daily_talked_npcs(cid, day_2).unwrap().is_empty());
        cid
    };

    // Reopen DB (idempotent v16 migration & durable data)
    let db2 = Database::open_with_mode(&db_path, DbJournalMode::Mvcc).unwrap();
    let reloaded = db2.get_npc_bond(cid, "npc_m01_forge_master").unwrap();
    assert_eq!(reloaded.affinity, 74);
    assert_eq!(reloaded.pk_wins, 1);
    assert_eq!(db2.list_daily_talked_npcs(cid, day_1).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
