//! TODO #2 verification: Pure-functional multi-account remembered credential store
//! (10-slot LRU cap, zero plaintext password contract, expiry/invalid-token graceful degradation,
//! corrupt JSON tolerance, multi-tab unused-account selector, and native 0600 file persistence).

use std::time::{SystemTime, UNIX_EPOCH};

use game_client::platform::account_store::{
    clear_token_keep_username, find_account, has_usable_token, load_remembered_accounts_from_path,
    parse_store_json, pick_next_unused_account, pick_preferred_account, remove_remembered_account,
    save_remembered_accounts_to_path, serialize_store_json, set_remember_enabled,
    update_char_metadata, upsert_remembered_account, RememberedAccountStore,
    MAX_REMEMBERED_ACCOUNTS,
};

#[test]
fn upsert_sorts_deduplicates_caps_at_ten_and_never_serializes_passwords() {
    let mut store = RememberedAccountStore::default();
    let now = 1_800_000_000_000i64;
    let exp = now + 86_400_000;

    for idx in 0..13 {
        store = upsert_remembered_account(
            &store,
            &format!("hero_{idx:02}"),
            &format!("rem_{idx:064x}"),
            exp,
            now + idx * 1_000,
        );
    }

    assert_eq!(store.accounts.len(), MAX_REMEMBERED_ACCOUNTS);
    assert_eq!(store.last_username.as_deref(), Some("hero_12"));
    assert_eq!(store.accounts[0].username, "hero_12");
    assert_eq!(store.accounts[9].username, "hero_03");
    assert!(find_account(&store, "hero_00").is_none());

    store = update_char_metadata(&store, "hero_12", "紫霄剑尊", Some("天剑阁"), now + 20_000);
    let top = pick_preferred_account(&store).expect("preferred account");
    assert_eq!(top.username, "hero_12");
    assert_eq!(top.last_char_name.as_deref(), Some("紫霄剑尊"));
    assert_eq!(top.last_sect_zh.as_deref(), Some("天剑阁"));
    assert!(has_usable_token(top, now + 25_000));

    let json = serialize_store_json(&store);
    assert!(
        !json.to_ascii_lowercase().contains("password"),
        "serialized remembered store must NEVER contain password fields: {json}"
    );
    let roundtrip = parse_store_json(&json);
    assert_eq!(roundtrip, store);
}

#[test]
fn clear_token_keeps_username_and_remove_updates_last_username() {
    let now = 1_800_000_000_000i64;
    let exp = now + 10_000;
    let mut store = RememberedAccountStore::default();
    store = upsert_remembered_account(&store, "alpha", "rem_1111", exp, now + 100);
    store = upsert_remembered_account(&store, "beta", "rem_2222", exp, now + 200);
    store = update_char_metadata(&store, "beta", "流风道君", Some("灵虚宫"), now + 250);

    let cleared = clear_token_keep_username(&store, "beta");
    let beta = find_account(&cleared, "beta").expect("beta username retained");
    assert!(beta.remember_token.is_empty());
    assert_eq!(beta.expires_at_ms, 0);
    assert_eq!(beta.last_char_name.as_deref(), Some("流风道君"));
    assert!(!has_usable_token(beta, now + 500));

    let removed = remove_remembered_account(&cleared, "beta");
    assert!(find_account(&removed, "beta").is_none());
    assert_eq!(removed.last_username.as_deref(), Some("alpha"));
    assert_eq!(
        pick_preferred_account(&removed).map(|e| e.username.as_str()),
        Some("alpha")
    );
}

#[test]
fn pick_next_unused_account_prioritizes_valid_tokens_for_five_box_tabs() {
    let now = 1_800_000_000_000i64;
    let mut store = RememberedAccountStore::default();
    store = upsert_remembered_account(&store, "acc1", "rem_a1", now + 60_000, now + 500);
    store = upsert_remembered_account(&store, "acc2", "rem_expired", now - 10, now + 400);
    store = upsert_remembered_account(&store, "acc3", "rem_a3", now + 60_000, now + 300);

    let next_for_tab2 = pick_next_unused_account(&store, &["acc1"], now).expect("pick tab2");
    assert_eq!(next_for_tab2.username, "acc3");

    let next_for_tab3 =
        pick_next_unused_account(&store, &["acc1", "acc3"], now).expect("pick tab3");
    assert_eq!(next_for_tab3.username, "acc2");

    assert!(pick_next_unused_account(&store, &["acc1", "acc2", "acc3"], now).is_none());
}

#[test]
fn corrupt_json_recovers_safely_and_native_file_persists_with_0600_mode() {
    let empty = parse_store_json("{not valid json!!!");
    assert!(empty.accounts.is_empty());
    assert!(empty.remember_enabled);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "xianmeng_acc_store_{}_{}",
        std::process::id(),
        nanos
    ));
    let file = dir.join("remembered_accounts.json");

    let mut store = RememberedAccountStore::default();
    store = set_remember_enabled(&store, true);
    store = upsert_remembered_account(&store, "native_hero", "rem_native_tok", 2_000_000_000_000, 100);
    save_remembered_accounts_to_path(&file, &store).expect("save native file");

    let loaded = load_remembered_accounts_from_path(&file);
    assert_eq!(loaded, store);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "remembered account file must be 0600");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
