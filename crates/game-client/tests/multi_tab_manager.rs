//! TODO #4 verification: Pure-functional built-in multi-tab (`1..=5`) coordinator,
//! hard 5-tab ceiling enforcement, active/inactive/last-tab close transitions, duplicate-account
//! detection across tabs, alert priority merging, and multi-account remember-store integration.

use game_client::platform::account_store::{
    pick_next_unused_account, upsert_remembered_account, RememberedAccountStore,
};
use game_client::platform::tab_manager::{
    active_usernames_excluding, can_open_new_tab, close_tab, compute_tab_display_title,
    find_duplicate_username_slot, open_tab, switch_tab, CloseTabOutcome, TabAlertKind, TabRoster,
    MAX_MULTI_TABS,
};

#[test]
fn multi_tab_enforces_five_tab_hard_ceiling_and_reuses_slots_after_close() {
    let mut roster = TabRoster::single_initial();
    assert_eq!(MAX_MULTI_TABS, 5);
    assert_eq!(roster.slots.len(), 1);
    assert!(can_open_new_tab(&roster));

    for expected_len in 2..=MAX_MULTI_TABS {
        let (next, new_id) = open_tab(&roster).expect("open within 5-tab ceiling");
        assert_eq!(next.slots.len(), expected_len);
        assert_eq!(next.active_index, expected_len - 1);
        assert_eq!(next.slots[next.active_index].tab_id, new_id);
        roster = next;
    }

    assert!(!can_open_new_tab(&roster));
    let err = open_tab(&roster).expect_err("6th tab must be rejected");
    assert!(err.contains("5"));
    assert_eq!(roster.slots.len(), 5);

    // Closing inactive tab #1 (index 0) shifts active index from 4 -> 3 and frees 1 slot.
    let (after_close, outcome) = close_tab(&roster, 0);
    assert_eq!(
        outcome,
        CloseTabOutcome::ClosedInactive { removed_tab_id: 1 }
    );
    assert_eq!(after_close.slots.len(), 4);
    assert_eq!(after_close.active_index, 3);
    assert!(can_open_new_tab(&after_close));

    let (reopened, new_id) = open_tab(&after_close).expect("reopen after closing a slot");
    assert_eq!(reopened.slots.len(), 5);
    assert_eq!(new_id, 6);
}

#[test]
fn close_active_and_last_tab_preserve_invariants_and_clear_alerts_on_switch() {
    let mut roster = TabRoster::single_initial();
    let (r2, _) = open_tab(&roster).unwrap();
    let (mut r3, _) = open_tab(&r2).unwrap();
    r3.slots[0].alert = TabAlertKind::UnreadChat;
    r3.slots[0].unread_count = 4;
    r3.slots[1].alert = TabAlertKind::BattleActionRequired;

    // Switch to tab 0 clears UnreadChat & unread_count
    let r_sw = switch_tab(&r3, 0).expect("switch to 0");
    assert_eq!(r_sw.active_index, 0);
    assert_eq!(r_sw.slots[0].alert, TabAlertKind::None);
    assert_eq!(r_sw.slots[0].unread_count, 0);
    // BattleActionRequired on tab 1 stays untouched until tab 1 submits
    let r_sw1 = switch_tab(&r_sw, 1).expect("switch to 1");
    assert_eq!(r_sw1.slots[1].alert, TabAlertKind::BattleActionRequired);

    // Close active tab 1 -> switches cleanly to slot 1 (formerly tab 2)
    let (r_after_mid, out_mid) = close_tab(&r_sw1, 1);
    assert!(matches!(
        out_mid,
        CloseTabOutcome::ClosedActiveSwitchedTo {
            next_active_index: 1,
            ..
        }
    ));
    assert_eq!(r_after_mid.slots.len(), 2);

    // Close down to 1 tab, then closing the last tab resets to clean login slot instead of empty
    let (mut r_one, _) = close_tab(&r_after_mid, 1);
    assert_eq!(r_one.slots.len(), 1);
    r_one.slots[0].username = Some("hero_a".into());
    r_one.slots[0].char_name = Some("青云剑尊".into());
    let (r_reset, out_last) = close_tab(&r_one, 0);
    assert!(matches!(out_last, CloseTabOutcome::ResetLastTabToLogin { .. }));
    assert_eq!(r_reset.slots.len(), 1);
    assert!(r_reset.slots[0].username.is_none());
    assert!(r_reset.slots[0].char_name.is_none());

    // Priority merge invariant
    assert_eq!(
        TabAlertKind::UnreadChat.merge(TabAlertKind::PvpAmbush),
        TabAlertKind::PvpAmbush
    );
    assert_eq!(
        TabAlertKind::PvpAmbush.merge(TabAlertKind::PartyInvite),
        TabAlertKind::PvpAmbush
    );
    roster = r_reset;
    assert_eq!(compute_tab_display_title(0, None, None), "窗口 1");
    assert_eq!(compute_tab_display_title(0, Some("玄玉"), Some("u1")), "玄玉");
    assert_eq!(compute_tab_display_title(2, None, Some("u3")), "u3");
    assert_eq!(roster.slots.len(), 1);
}

#[test]
fn duplicate_account_detection_and_remembered_five_box_auto_fill() {
    let now = 1_800_000_000_000i64;
    let mut store = RememberedAccountStore::default();
    for i in 1..=5 {
        store = upsert_remembered_account(
            &store,
            &format!("box_{i}"),
            &format!("rem_tok_{i}"),
            now + 60_000,
            now + i * 100,
        );
    }

    let mut roster = TabRoster::single_initial();
    roster.slots[0].username = Some("box_5".into());

    for slot_idx in 1..MAX_MULTI_TABS {
        let (mut next, new_id) = open_tab(&roster).unwrap();
        let used = active_usernames_excluding(&next, new_id);
        let used_refs: Vec<&str> = used.iter().map(String::as_str).collect();
        let suggested = pick_next_unused_account(&store, &used_refs, now)
            .expect("must suggest distinct remembered account");
        assert!(find_duplicate_username_slot(&next, &suggested.username, new_id).is_none());
        next.slots[slot_idx].username = Some(suggested.username.clone());
        roster = next;
    }

    // Attempting to log in with box_5 on tab 5 detects conflict with slot #1
    let tab5_id = roster.slots[4].tab_id;
    assert_eq!(find_duplicate_username_slot(&roster, "box_5", tab5_id), Some(1));
    assert_eq!(find_duplicate_username_slot(&roster, "box_5", roster.slots[0].tab_id), None);
}
