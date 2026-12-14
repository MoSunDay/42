//! Exhaustive pure-function unit tests for all-battle vigor accounting,
//! bounds, daily soft caps, 24h anti-win-trading ladder, quick retreat, and consumption.

use game_data::GameData;
use xianlife::ports::{BattleKind, BattleVigorEvent, VigorState};
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};
use xianlife::vigor::{
    consume_vigor, craft_vigor_talisman, reset_daily_vigor_window_if_needed,
    settle_battle_vigor, starter_vigor_state, use_vigor_talisman,
};
use xianlife::LifeError;

const ALL_BATTLE_KINDS: [BattleKind; 12] = [
    BattleKind::GuildWar,
    BattleKind::SpiritConvoyPvp,
    BattleKind::PvpWild,
    BattleKind::HexagramTrials,
    BattleKind::StarMansions,
    BattleKind::FivePeaksPurge,
    BattleKind::TaixuLabyrinth,
    BattleKind::NineHeavensTower,
    BattleKind::DaoSparring,
    BattleKind::InteractivePve,
    BattleKind::PetRealmAmbush,
    BattleKind::PetRealmHourlyBoss,
];

fn load_spec() -> LifeSkillSpec {
    let data = GameData::load_embedded().expect("embedded GameData");
    load_embedded_spec(&data).expect("embedded life_skills spec")
}

fn make_event(kind: BattleKind, won: bool) -> BattleVigorEvent {
    BattleVigorEvent {
        battle_id: 1001,
        char_id: 42,
        opponent_char_id: Some(99),
        battle_kind: kind,
        won,
        total_turns: 8,
        loser_retreated: false,
        same_opponent_wins_24h: 0,
        current_day_key: 20261213,
    }
}

#[test]
fn every_battle_kind_gains_vigor_on_win_and_loses_vigor_on_defeat() {
    let spec = load_spec();
    let initial = VigorState {
        current_vigor: 200,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };

    for kind in ALL_BATTLE_KINDS {
        let win_out = settle_battle_vigor(&spec, &initial, &make_event(kind, true));
        assert!(
            win_out.actual_delta > 0,
            "victory in {kind:?} must strictly increase vigor"
        );
        assert_eq!(
            win_out.next_state.current_vigor,
            200 + win_out.actual_delta as u32
        );
        assert!(!win_out.capped_at_max);
        assert!(!win_out.suspicious_win_trade);

        let loss_out = settle_battle_vigor(&spec, &initial, &make_event(kind, false));
        assert!(
            loss_out.actual_delta < 0,
            "defeat in {kind:?} must strictly decrease vigor"
        );
        assert_eq!(
            loss_out.next_state.current_vigor as i32,
            200 + loss_out.actual_delta
        );
    }
}

#[test]
fn enforces_zero_floor_and_max_cap_boundaries() {
    let spec = load_spec();

    // Near-zero defeat floors cleanly at 0 (never negative)
    let low = VigorState {
        current_vigor: 5,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };
    let loss = settle_battle_vigor(&spec, &low, &make_event(BattleKind::GuildWar, false));
    assert_eq!(loss.next_state.current_vigor, 0);
    assert_eq!(loss.actual_delta, -5);

    // Already zero defeat stays at 0
    let zero_loss = settle_battle_vigor(&spec, &loss.next_state, &make_event(BattleKind::PvpWild, false));
    assert_eq!(zero_loss.next_state.current_vigor, 0);
    assert_eq!(zero_loss.actual_delta, 0);

    // Near-max victory caps cleanly at 1000
    let near_max = VigorState {
        current_vigor: 985,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };
    let win_cap = settle_battle_vigor(&spec, &near_max, &make_event(BattleKind::PvpWild, true));
    assert_eq!(win_cap.next_state.current_vigor, 1000);
    assert_eq!(win_cap.actual_delta, 15);
    assert!(win_cap.capped_at_max);

    // Already at max -> capped_at_max = true, actual_delta = 0
    let already_max = settle_battle_vigor(&spec, &win_cap.next_state, &make_event(BattleKind::PvpWild, true));
    assert_eq!(already_max.next_state.current_vigor, 1000);
    assert_eq!(already_max.actual_delta, 0);
    assert!(already_max.capped_at_max);
}

#[test]
fn pvp_same_opponent_decay_and_quick_retreat_anti_win_trade() {
    let spec = load_spec();
    let base = starter_vigor_state(&spec, 20261213);

    // PvpWild base win = 45
    let cases = [
        (0u32, 45i32, false), // 1st win -> 100%
        (2, 45, false),       // 3rd win -> 100%
        (3, 22, false),       // 4th win -> 50% (45 * 5000 / 10000 = 22)
        (5, 22, false),       // 6th win -> 50%
        (6, 9, true),         // 7th win -> 20% (45 * 2000 / 10000 = 9), flagged suspicious
        (9, 9, true),         // 10th win -> 20%, flagged suspicious
        (10, 2, true),        // 11th win -> floor +2, flagged suspicious
        (25, 2, true),        // 26th win -> still >= +2 ("any win adds vigor")
    ];

    for (prior_wins, expected_delta, expected_suspicious) in cases {
        let mut ev = make_event(BattleKind::PvpWild, true);
        ev.same_opponent_wins_24h = prior_wins;
        let out = settle_battle_vigor(&spec, &base, &ev);
        assert_eq!(
            out.actual_delta, expected_delta,
            "mismatch for prior_wins={prior_wins}"
        );
        assert_eq!(
            out.suspicious_win_trade, expected_suspicious,
            "suspicious mismatch for prior_wins={prior_wins}"
        );
    }

    // 1-turn quick retreat win-trade -> compressed to floor +2 and flagged suspicious
    let mut quick = make_event(BattleKind::PvpWild, true);
    quick.total_turns = 1;
    quick.loser_retreated = true;
    let q_out = settle_battle_vigor(&spec, &base, &quick);
    assert_eq!(q_out.actual_delta, 2);
    assert!(q_out.suspicious_win_trade);

    // Quick-retreating loser STILL suffers full defeat penalty (-25)
    let mut quick_loss = make_event(BattleKind::PvpWild, false);
    quick_loss.total_turns = 1;
    quick_loss.loser_retreated = true;
    let ql_out = settle_battle_vigor(&spec, &base, &quick_loss);
    assert_eq!(ql_out.actual_delta, -25);
}

#[test]
fn daily_soft_cap_tiers_and_day_rollover_behave_deterministically() {
    let spec = load_spec();
    // GuildWar base win = 80
    let tier_checks = [
        (0u32, 80i32),    // < 400 -> 100%
        (399, 80),        // < 400 -> 100%
        (400, 48),        // 400..700 -> 60%
        (700, 20),        // 700..1000 -> 25%
        (1000, 2),        // >= 1000 -> floor +2
    ];
    for (gained, expected) in tier_checks {
        let st = VigorState {
            current_vigor: 100,
            daily_vigor_gained: gained,
            daily_vigor_day_key: 20261213,
            daily_talisman_used: 3,
            daily_talisman_day_key: 20261213,
        };
        let out = settle_battle_vigor(&spec, &st, &make_event(BattleKind::GuildWar, true));
        assert_eq!(out.actual_delta, expected, "soft cap mismatch at daily_gained={gained}");
    }

    // Next day resets daily_vigor_gained to 0 without clobbering daily_talisman_used
    let yesterday = VigorState {
        current_vigor: 100,
        daily_vigor_gained: 1050,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 4,
        daily_talisman_day_key: 20261213,
    };
    let rolled = reset_daily_vigor_window_if_needed(&yesterday, 20261214);
    assert_eq!(rolled.daily_vigor_gained, 0);
    assert_eq!(rolled.daily_vigor_day_key, 20261214);
    assert_eq!(rolled.daily_talisman_used, 4);

    let mut next_day_ev = make_event(BattleKind::GuildWar, true);
    next_day_ev.current_day_key = 20261214;
    let out = settle_battle_vigor(&spec, &yesterday, &next_day_ev);
    assert_eq!(out.actual_delta, 80);
    assert_eq!(out.next_state.daily_vigor_gained, 80);
}

#[test]
fn consume_vigor_enforces_positive_cost_and_sufficient_balance() {
    let st = VigorState {
        current_vigor: 120,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };

    assert!(matches!(consume_vigor(&st, 0), Err(LifeError::InvalidInput(_))));
    assert_eq!(
        consume_vigor(&st, 150),
        Err(LifeError::InsufficientVigor {
            required: 150,
            available: 120
        })
    );
    let (next, spent) = consume_vigor(&st, 80).expect("sufficient vigor");
    assert_eq!(spent, 80);
    assert_eq!(next.current_vigor, 40);
}

#[test]
fn talisman_craft_loss_and_daily_cap_anti_monopoly() {
    let spec = load_spec();
    let rich = VigorState {
        current_vigor: 350,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };

    // Craft 2 talismans: 200 vigor + 4000 silver -> 2 talismans (each restores 80 -> 20% conversion sink)
    let crafted = craft_vigor_talisman(&spec, &rich, 2, 10_000).expect("craft 2 talismans");
    assert_eq!(crafted.talismans_crafted, 2);
    assert_eq!(crafted.vigor_spent, 200);
    assert_eq!(crafted.silver_spent, 4_000);
    assert_eq!(crafted.next_state.current_vigor, 150);

    // Insufficient vigor / silver rejections
    assert!(matches!(
        craft_vigor_talisman(&spec, &crafted.next_state, 2, 10_000),
        Err(LifeError::InsufficientVigor { required: 200, available: 150 })
    ));
    assert!(matches!(
        craft_vigor_talisman(&spec, &rich, 2, 1_000),
        Err(LifeError::InsufficientSilver { required: 4_000, available: 1_000 })
    ));

    // Buyer consumes up to daily limit = 5 talismans (+400 vigor max/day)
    let low_buyer = VigorState {
        current_vigor: 50,
        daily_vigor_gained: 0,
        daily_vigor_day_key: 20261213,
        daily_talisman_used: 0,
        daily_talisman_day_key: 20261213,
    };
    let u1 = use_vigor_talisman(&spec, &low_buyer, 3, 20261213).expect("use 3");
    assert_eq!(u1.vigor_restored, 240);
    assert_eq!(u1.next_state.current_vigor, 290);
    assert_eq!(u1.daily_remaining_uses, 2);

    let u2 = use_vigor_talisman(&spec, &u1.next_state, 2, 20261213).expect("use 2");
    assert_eq!(u2.vigor_restored, 160);
    assert_eq!(u2.next_state.current_vigor, 450);
    assert_eq!(u2.daily_remaining_uses, 0);

    // 6th talisman on same day blocked by anti-monopoly cap
    assert_eq!(
        use_vigor_talisman(&spec, &u2.next_state, 1, 20261213),
        Err(LifeError::DailyTalismanLimitReached { used: 5, daily_limit: 5 })
    );

    // Next day resets daily talisman quota cleanly
    let u_next_day = use_vigor_talisman(&spec, &u2.next_state, 1, 20261214).expect("next day use");
    assert_eq!(u_next_day.vigor_restored, 80);
    assert_eq!(u_next_day.daily_remaining_uses, 4);

    // Full vigor rejects use cleanly
    let full = VigorState { current_vigor: 1000, ..u_next_day.next_state };
    assert_eq!(
        use_vigor_talisman(&spec, &full, 1, 20261214),
        Err(LifeError::VigorAlreadyFull { max_vigor: 1000 })
    );
}
