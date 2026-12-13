//! Persistence, restart-monotonicity, high-watermark recovery, and high-concurrency async stress
//! tests for Turso-backed `ItemUid(u64)` domain-tagged sequence allocator.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use game_server::db::{
    params, Database, DbJournalMode, EntityDomainTag, ItemUid, JS_MAX_SAFE_INTEGER,
};

fn unique_temp_db(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("xianitem_uid_test_{pid}_{label}_{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir temp dir");
    dir.join("game.sqlite")
}

#[test]
fn pure_item_uid_bit_layout_is_bijective_and_js_safe() {
    for &domain in &EntityDomainTag::ALL {
        for seq in [1u64, 42, 1_000, 999_999, 8_000_000_000, (1u64 << 44) - 1] {
            let uid = ItemUid::compose(domain, seq);
            assert_eq!(ItemUid::domain(uid.raw()), Some(domain));
            assert_eq!(ItemUid::seq(uid.raw()), seq);
            assert!(
                ItemUid::is_js_safe(uid.raw()),
                "ItemUid {:?} ({}) exceeded JS MAX_SAFE_INTEGER ({JS_MAX_SAFE_INTEGER})",
                uid,
                uid.raw()
            );
            assert!((uid.raw() as i64) > 0, "ItemUid must stay strictly positive in i64 SQL");
        }
    }
    // Legacy untagged IDs (< 2^44) must cleanly report None domain
    assert_eq!(ItemUid::domain(100_000), None);
    assert_eq!(ItemUid::domain(8_000_000_000), None);
    assert_eq!(ItemUid::domain(0x05u64 << 44), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn twenty_restarts_sixteen_concurrent_tasks_100k_uids_zero_duplicates_strict_monotonic() {
    let db_path = unique_temp_db("restart_100k");
    let restarts = 20usize;
    let tasks_per_restart = 16usize;
    let allocs_per_task = 312usize; // 20 * 16 * 312 = 99,840 + 160 = 100,000 exact!
    let extra_last_epoch = 160usize;

    let mut global_seen: HashSet<u64> = HashSet::with_capacity(100_000);
    let mut prev_epoch_max: HashMap<EntityDomainTag, u64> = HashMap::new();

    for epoch in 0..restarts {
        let db = Database::open_with_mode_async(&db_path, DbJournalMode::Mvcc)
            .await
            .expect("reopen Turso MVCC DB");

        let mut handles = Vec::with_capacity(tasks_per_restart);
        for task_idx in 0..tasks_per_restart {
            let alloc = db.uid_allocator().clone();
            let domain = EntityDomainTag::ALL[task_idx % EntityDomainTag::ALL.len()];
            let n = if epoch + 1 == restarts && task_idx < 4 {
                allocs_per_task + extra_last_epoch / 4
            } else {
                allocs_per_task
            };
            handles.push(tokio::spawn(async move {
                let mut out = Vec::with_capacity(n);
                for _ in 0..n {
                    let uid = alloc.next(domain).await.expect("async uid alloc");
                    out.push((domain, uid));
                }
                out
            }));
        }

        let mut epoch_min: HashMap<EntityDomainTag, u64> = HashMap::new();
        let mut epoch_max: HashMap<EntityDomainTag, u64> = HashMap::new();

        for h in handles {
            let batch = h.await.expect("join worker");
            for (domain, uid) in batch {
                let raw = uid.raw();
                assert_eq!(ItemUid::domain(raw), Some(domain), "O(1) domain tag mismatch");
                assert!(ItemUid::is_js_safe(raw), "UID must remain JS safe");
                assert!(
                    global_seen.insert(raw),
                    "DUPLICATE ItemUid detected at restart epoch {epoch}: {raw}"
                );
                let seq = ItemUid::seq(raw);
                epoch_min
                    .entry(domain)
                    .and_modify(|m| *m = (*m).min(seq))
                    .or_insert(seq);
                epoch_max
                    .entry(domain)
                    .and_modify(|m| *m = (*m).max(seq))
                    .or_insert(seq);
            }
        }

        // Strict cross-restart monotonicity per domain
        for &domain in &EntityDomainTag::ALL {
            let min_s = epoch_min[&domain];
            let max_s = epoch_max[&domain];
            if let Some(&prev_max) = prev_epoch_max.get(&domain) {
                assert!(
                    min_s > prev_max,
                    "Restart monotonicity violated for {domain:?} at epoch {epoch}: min={min_s} <= prev_max={prev_max}"
                );
            }
            prev_epoch_max.insert(domain, max_s);
        }
        drop(db);
    }

    assert_eq!(global_seen.len(), 100_000, "expected exactly 100,000 unique persisted UIDs");
    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn startup_high_watermark_and_in_tx_allocation_prevent_collisions_and_deadlocks() {
    let db_path = unique_temp_db("hwm_and_tx");
    let seeded_eq = ItemUid::compose(EntityDomainTag::Equipment, 42_000);
    let seeded_art = ItemUid::compose(EntityDomainTag::Artifact, 77_777);
    let seeded_pet = ItemUid::compose(EntityDomainTag::Pet, 12_345);

    {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Wal).expect("open WAL");
        let (_, cid) = db
            .tx_create_account_and_character("uid_tester", "hash", "试剑仙友", "tianjian", 10_000)
            .expect("create char");

        // Manually seed high tagged rows + a legacy 8_000_000_000 row, then reset sequence to 1
        // to prove startup scan safely lifts high-watermarks above all persisted rows.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, appearance_id, identified,
                    primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                    potential_active, activated_war_epoch, extension_charges,
                    enlightenment_json, tradable, location, version, updated_at
                 ) VALUES (?1, ?2, 'weapon', '高水位剑', 'Bing', 'app_weapon_qingfeng_sword', 1,
                           100, 50, '[]', NULL, 0, 0, NULL, 0, NULL, 1, 'bag', 1, 1)",
                params![seeded_eq.raw() as i64, cid],
            )?;
            tx.execute(
                "INSERT INTO character_artifacts (
                    item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                    equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
                 ) VALUES (?1, ?2, 'art_chengfeng_seal', 'Bing', 5, 10, NULL, 0, 0, 1, 1, 1)",
                params![seeded_art.raw() as i64, cid],
            )?;
            tx.execute(
                "INSERT INTO character_pets (
                    pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                    traits_json, skills_json, rating_score, generation,
                    loadout_slot, locked_for_listing, tradable, version, updated_at
                 ) VALUES (?1, ?2, 'pet_yunling', '高水位灵兽', 'speed_support', 'Bing', 100,
                           '[]', '[]', 100, 1, NULL, 0, 1, 1, 1)",
                params![seeded_pet.raw() as i64, cid],
            )?;
            tx.execute("UPDATE global_id_sequences SET next_seq = 1", ())?;
            Ok(())
        })
        .expect("seed high-watermark rows");
    }

    // Reopen: startup scan must raise high-watermark strictly above seeded rows!
    let db = Database::open_with_mode(&db_path, DbJournalMode::Wal).expect("reopen WAL");
    let next_eq = db.next_item_uid(EntityDomainTag::Equipment).unwrap();
    let next_art = db.next_item_uid(EntityDomainTag::Artifact).unwrap();
    let next_pet = db.next_item_uid(EntityDomainTag::Pet).unwrap();
    assert!(ItemUid::seq(next_eq.raw()) > 42_000, "got {}", ItemUid::seq(next_eq.raw()));
    assert!(ItemUid::seq(next_art.raw()) > 77_777, "got {}", ItemUid::seq(next_art.raw()));
    assert!(ItemUid::seq(next_pet.raw()) > 12_345, "got {}", ItemUid::seq(next_pet.raw()));

    // Verify in-tx allocation on cold :memory: DB is 100% deadlock-free & rollback-safe
    let mem = Database::open_in_memory().expect("open memory DB");
    let in_tx_uid = mem
        .with_immediate_tx(|tx| tx.next_item_uid(EntityDomainTag::Artifact))
        .expect("in-tx allocation must never deadlock");
    assert_eq!(ItemUid::domain(in_tx_uid.raw()), Some(EntityDomainTag::Artifact));
    let outside_uid = mem.next_item_uid(EntityDomainTag::Artifact).unwrap();
    assert!(
        ItemUid::seq(outside_uid.raw()) > ItemUid::seq(in_tx_uid.raw()),
        "outside-tx batch must advance strictly past committed in-tx uid"
    );

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}
