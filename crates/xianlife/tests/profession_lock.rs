//! Exhaustive tests for single-profession lock and 7-day anti-arbitrage respec rules.

use game_data::GameData;
use xianlife::ports::{LifeActionKind, LifeProfile, LifeSkillKind, VigorState};
use xianlife::profession::{
    assert_can_execute, assert_can_execute_action, learn_profession,
    remaining_respec_cooldown_secs, respec_profession,
};
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};
use xianlife::LifeError;

const DAY_MS: i64 = 86_400_000;

fn load_spec() -> LifeSkillSpec {
    let data = GameData::load_embedded().expect("embedded GameData");
    load_embedded_spec(&data).expect("embedded life_skills spec")
}

fn fresh_profile(char_id: u64, vigor: u32) -> LifeProfile {
    LifeProfile {
        char_id,
        profession: None,
        vigor: VigorState {
            current_vigor: vigor,
            daily_vigor_gained: 0,
            daily_vigor_day_key: 20261213,
            daily_talisman_used: 0,
            daily_talisman_day_key: 20261213,
        },
        season_score: 0,
        lifetime_score: 0,
        total_crafts: 0,
        best_rank: None,
        last_respec_at_ms: None,
        ..LifeProfile::default()
    }
}

#[test]
fn single_profession_lock_forbids_second_skill_and_cross_track_execution() {
    let base = fresh_profile(1001, 400);
    assert_eq!(
        assert_can_execute(&base, LifeSkillKind::EquipForge),
        Err(LifeError::ProfessionNotLearned)
    );

    let t0 = 1_797_000_000_000i64;
    let learned = learn_profession(&base, LifeSkillKind::EquipForge, t0).expect("learn first skill");
    assert_eq!(learned.profession, Some(LifeSkillKind::EquipForge));
    assert_eq!(learned.vigor.current_vigor, 400);

    // Attempting to learn a second profession MUST fail cleanly
    let second = learn_profession(&learned, LifeSkillKind::BeastTaming, t0 + 1000);
    assert_eq!(
        second,
        Err(LifeError::ProfessionAlreadyLearned {
            current: "equip_forge".into()
        })
    );

    // Matching actions allowed; cross-profession actions strictly rejected
    assert!(assert_can_execute_action(&learned, LifeActionKind::ForgeEquip).is_ok());
    for forbidden in [
        LifeActionKind::BrewMedicine,
        LifeActionKind::CraftArtifact,
        LifeActionKind::RefineArtifactEssence,
        LifeActionKind::TameLearnBook,
        LifeActionKind::TameFusePets,
    ] {
        assert!(
            matches!(
                assert_can_execute_action(&learned, forbidden),
                Err(LifeError::ProfessionMismatch { .. })
            ),
            "EquipForge must not execute {forbidden:?}"
        );
    }
}

#[test]
fn respec_enforces_confirmation_7_day_cooldown_silver_fee_and_score_wipe() {
    let spec = load_spec();
    let t0 = 1_797_000_000_000i64;
    let mut prof = learn_profession(&fresh_profile(1002, 820), LifeSkillKind::Alchemy, t0).unwrap();
    prof.season_score = 4_850;
    prof.lifetime_score = 18_200;
    prof.total_crafts = 75;
    prof.best_rank = Some(2);

    // 1. Must require explicit double confirmation
    assert!(matches!(
        respec_profession(&spec, &prof, LifeSkillKind::BeastTaming, 500_000, false, t0 + 8 * DAY_MS),
        Err(LifeError::InvalidInput(_))
    ));

    // 2. Rejects switching to same profession
    assert_eq!(
        respec_profession(&spec, &prof, LifeSkillKind::Alchemy, 500_000, true, t0 + 8 * DAY_MS),
        Err(LifeError::RespecSameProfession)
    );

    // 3. Rejects within 7-day cooldown window
    let day_6 = t0 + 6 * DAY_MS;
    assert_eq!(remaining_respec_cooldown_secs(&spec, &prof, day_6), 86_400);
    assert_eq!(
        respec_profession(&spec, &prof, LifeSkillKind::BeastTaming, 500_000, true, day_6),
        Err(LifeError::RespecOnCooldown {
            remaining_secs: 86_400
        })
    );

    // 4. Rejects insufficient silver (< 100,000)
    let day_7 = t0 + 7 * DAY_MS;
    assert_eq!(
        respec_profession(&spec, &prof, LifeSkillKind::BeastTaming, 99_999, true, day_7),
        Err(LifeError::InsufficientSilver {
            required: 100_000,
            available: 99_999
        })
    );

    // 5. Valid respec wipes old seasonal score & rank, archives old lifetime honor, preserves vigor
    let out = respec_profession(&spec, &prof, LifeSkillKind::BeastTaming, 150_000, true, day_7)
        .expect("valid respec at 7 days");
    assert_eq!(out.previous_profession, LifeSkillKind::Alchemy);
    assert_eq!(out.new_profession, LifeSkillKind::BeastTaming);
    assert_eq!(out.silver_spent, 100_000);
    assert_eq!(out.wiped_season_score, 4_850);
    assert_eq!(out.archived_lifetime_score, 18_200);
    assert_eq!(out.next_profile.profession, Some(LifeSkillKind::BeastTaming));
    assert_eq!(out.next_profile.season_score, 0);
    assert_eq!(out.next_profile.lifetime_score, 18_200); // 总积分永久保留
    assert_eq!(out.next_profile.active_rank, None);
    assert_eq!(out.next_profile.active_rank_score, 0);
    assert_eq!(out.next_profile.total_crafts, 0);
    assert_eq!(out.next_profile.best_rank, None);
    assert_eq!(out.next_profile.vigor.current_vigor, 820);
    assert_eq!(out.next_respec_ready_at_ms, day_7 + 7 * DAY_MS);

    // Immediately trying to hop back is locked for another 7 days
    assert!(matches!(
        respec_profession(&spec, &out.next_profile, LifeSkillKind::Alchemy, 500_000, true, day_7 + 1000),
        Err(LifeError::RespecOnCooldown { .. })
    ));
}
