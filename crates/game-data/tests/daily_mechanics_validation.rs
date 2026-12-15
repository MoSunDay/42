//! Validation gate ensuring all 7 daily activities declare distinct, non-empty mechanics.

use std::collections::BTreeSet;
use game_data::{validate_game_data, GameData};

#[test]
fn seven_daily_activities_declare_unique_non_empty_mechanics() {
    let data = GameData::load_embedded().expect("embedded game-data");
    validate_game_data(&data).expect("game-data validation must pass");
    assert_eq!(data.activities.activities.len(), 7);

    let mut titles = BTreeSet::new();
    let mut summaries = BTreeSet::new();
    for act in &data.activities.activities {
        assert!(
            !act.mechanic_title.trim().is_empty(),
            "activity {} missing mechanic_title",
            act.id
        );
        assert!(
            !act.mechanic_summary.trim().is_empty(),
            "activity {} missing mechanic_summary",
            act.id
        );
        assert!(
            titles.insert(act.mechanic_title.clone()),
            "duplicate mechanic_title across daily activities: {}",
            act.mechanic_title
        );
        assert!(
            summaries.insert(act.mechanic_summary.clone()),
            "duplicate mechanic_summary across daily activities: {}",
            act.mechanic_summary
        );
    }

    let star = data.activity("star_mansions").expect("star_mansions");
    assert!(star.mechanic_summary.contains("护法"));
    assert!(star.mechanic_summary.contains("同时死亡"));
    assert!(star.mechanic_summary.contains("退场"));
}
