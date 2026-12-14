//! Integration tests verifying 五岳诛邪, 九重问道塔, 太虚秘境, 论道演武 & 万灵栖境护灵使团
//! strictly scale across `1★ 戊-` .. `7★ 甲+` while preserving BossScript triggers & capture slots.

use game_ai::{
    build_dao_sparring_squad_with_star, build_five_peaks_encounter_with_star,
    build_pet_realm_guardian_squad_with_star, build_taixu_encounter_with_star,
    build_tower_guardian_encounter_with_star,
};
use game_core::BattleUnitInit;
use game_data::{ChallengeStar, GameData, Grade};
use shared_proto::BattleSide;

fn sum_hp(units: &[BattleUnitInit]) -> u64 {
    units.iter().map(|u| u.stats.hp as u64).sum()
}

#[test]
fn five_peaks_and_tower_scale_across_stars_and_preserve_scripts() {
    let data = GameData::load_embedded().unwrap();

    for stage in 1..=5u8 {
        let (u1, s1) = build_five_peaks_encounter_with_star(
            &data,
            stage,
            ChallengeStar::Star1WuMinus,
            BattleSide::TeamB,
            500 + stage as u64,
        );
        let (u6, s6) = build_five_peaks_encounter_with_star(
            &data,
            stage,
            ChallengeStar::Star6Jia,
            BattleSide::TeamB,
            500 + stage as u64,
        );
        let (u7, s7) = build_five_peaks_encounter_with_star(
            &data,
            stage,
            ChallengeStar::Star7JiaPlus,
            BattleSide::TeamB,
            500 + stage as u64,
        );
        assert_eq!(s1.encounter_id, s6.encounter_id);
        assert_eq!(s6.rules.len(), s7.rules.len());
        assert!(sum_hp(&u1) < sum_hp(&u6) && sum_hp(&u6) < sum_hp(&u7));
        assert!(u7.iter().all(|u| u.equipped_appearances.iter().all(|a| a.burn_active && a.grade == Grade::Jia)));
    }

    let (t1, ts1) = build_tower_guardian_encounter_with_star(
        &data,
        50,
        ChallengeStar::Star1WuMinus,
        BattleSide::TeamB,
        900,
    );
    let (t7, ts7) = build_tower_guardian_encounter_with_star(
        &data,
        50,
        ChallengeStar::Star7JiaPlus,
        BattleSide::TeamB,
        900,
    );
    assert_eq!(ts1.encounter_id, ts7.encounter_id);
    assert!(sum_hp(&t7) > sum_hp(&t1) * 2);
    assert!(t7[0].pet_roster.iter().all(|p| p.pet.grade == Grade::Jia && p.pet.burn_active));
}

#[test]
fn taixu_dao_sparring_and_pet_realm_guardians_scale_monotonically_and_reserve_capture_slot() {
    let data = GameData::load_embedded().unwrap();

    let mut prev_taixu = 0u64;
    let mut prev_dao = 0u64;
    let mut prev_guard = 0u64;

    for star in ChallengeStar::all() {
        let ambush = build_taixu_encounter_with_star(&data, false, star, BattleSide::TeamB, 11);
        let boss = build_taixu_encounter_with_star(&data, true, star, BattleSide::TeamB, 11);
        assert_eq!(ambush.len(), 3);
        assert_eq!(boss.len(), 5);
        let b_hp = sum_hp(&boss);
        assert!(b_hp > prev_taixu);
        prev_taixu = b_hp;

        let dao = build_dao_sparring_squad_with_star(&data, star, BattleSide::TeamB, 22);
        assert_eq!(dao.len(), 5);
        let d_hp = sum_hp(&dao);
        assert!(d_hp > prev_dao);
        prev_dao = d_hp;

        let guards = build_pet_realm_guardian_squad_with_star(
            &data,
            "azure_ward_guardians",
            star,
            BattleSide::TeamB,
            33,
        );
        assert_eq!(guards.len(), 4);
        // Slot 0 MUST stay free for the guaranteed Bing+ wild capturable pet!
        assert_eq!(
            guards.iter().map(|u| u.unit_ref.slot).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert!(guards.iter().all(|u| u.pet_roster[0].pet.grade == star.base_grade()));
        let g_hp = sum_hp(&guards);
        assert!(g_hp > prev_guard);
        prev_guard = g_hp;
    }

    for fid in &data.pet_realm.hourly_spawn.guardian_formations {
        let g = build_pet_realm_guardian_squad_with_star(
            &data,
            fid,
            ChallengeStar::Star6Jia,
            BattleSide::TeamB,
            44,
        );
        assert_eq!(g.len(), 4);
    }
}
