//! Integration tests verifying 二十八宿 & 六十四卦 squads strictly follow XianTier (`1★ 戊-` .. `7★ 甲+`).

use game_ai::{
    build_hexagram_sovereign_squad_with_star, build_star_mansion_squad_with_star,
    decide_hexagram_sovereign_turn_with_star, decide_star_mansion_turn_with_star,
    HexagramEncounterKind, PlayerTelemetryTracker, StarMansionFormation,
};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, UnitRef};

fn squad_power_sum(units: &[BattleUnitInit]) -> u64 {
    units
        .iter()
        .map(|u| {
            u.stats.hp as u64
                + u.stats.patk as u64
                + u.stats.matk as u64
                + u.stats.pdef as u64
                + u.stats.mdef as u64
                + u.stats.spd as u64
        })
        .sum()
}

#[test]
fn star_mansion_and_hexagram_scale_strictly_across_all_seven_stars() {
    let data = GameData::load_embedded().unwrap();

    let mut prev_star_power = 0u64;
    let mut prev_hex_power = 0u64;

    for star in ChallengeStar::all() {
        let sm = build_star_mansion_squad_with_star(
            &data,
            StarMansionFormation::AzureDragonControl,
            star,
            BattleSide::TeamB,
            4001,
        );
        let hx = build_hexagram_sovereign_squad_with_star(
            &data,
            HexagramEncounterKind::JiJiHarmony,
            star,
            BattleSide::TeamB,
            4002,
        );
        assert_eq!(sm.len(), 5);
        assert_eq!(hx.len(), 5);

        let expected_arts = data.challenge_tier(star).unwrap().artifact_slots as usize;
        for u in sm.iter().chain(hx.iter()) {
            assert_eq!(u.artifacts.equipped_count(), expected_arts);
            assert_eq!(u.pet_roster.len(), 1);
            assert_eq!(u.pet_roster[0].pet.grade, star.base_grade());
            assert_eq!(u.pet_roster[0].pet.burn_active, star == ChallengeStar::Star7JiaPlus);
            assert_eq!(u.equipped_appearances.len(), 6);
            assert!(u.equipped_appearances.iter().all(|a| {
                a.grade == star.base_grade() && a.burn_active == (star == ChallengeStar::Star7JiaPlus)
            }));
        }

        let sm_pow = squad_power_sum(&sm);
        let hx_pow = squad_power_sum(&hx);
        assert!(sm_pow > prev_star_power, "StarMansion power must rise at {star:?}");
        assert!(hx_pow > prev_hex_power, "Hexagram power must rise at {star:?}");
        prev_star_power = sm_pow;
        prev_hex_power = hx_pow;
    }

    // Spot-check 6★ 甲 vs 7★ 甲+ specific anchors
    let hx6 = build_hexagram_sovereign_squad_with_star(
        &data,
        HexagramEncounterKind::QianHeaven,
        ChallengeStar::Star6Jia,
        BattleSide::TeamB,
        99,
    );
    let hx7 = build_hexagram_sovereign_squad_with_star(
        &data,
        HexagramEncounterKind::QianHeaven,
        ChallengeStar::Star7JiaPlus,
        BattleSide::TeamB,
        99,
    );
    assert!(hx6.iter().all(|u| u.pet_roster[0].pet.grade == Grade::Jia && !u.pet_roster[0].pet.burn_active));
    assert!(hx7.iter().all(|u| u.pet_roster[0].pet.grade == Grade::Jia && u.pet_roster[0].pet.burn_active));
    assert!(squad_power_sum(&hx7) > squad_power_sum(&hx6));
}

#[test]
fn star_aware_ai_planners_execute_cleanly_on_wu_minus_and_jia_plus() {
    let data = GameData::load_embedded().unwrap();
    let player_units = |data: &GameData| -> Vec<BattleUnitInit> {
        [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi, ClassId::Tianjian]
            .iter()
            .enumerate()
            .map(|(slot, &cid)| {
                let cls = data.class(cid).unwrap();
                BattleUnitInit::hero(
                    UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
                    format!("玩家{slot}"),
                    cid,
                    cls.hero_asset_id.clone(),
                    compute_character_base_stats(data, cid).unwrap(),
                )
            })
            .collect()
    };

    for star in [ChallengeStar::Star1WuMinus, ChallengeStar::Star7JiaPlus] {
        let mut units = player_units(&data);
        units.extend(build_star_mansion_squad_with_star(
            &data,
            StarMansionFormation::WhiteTigerBurst,
            star,
            BattleSide::TeamB,
            777,
        ));
        let eng = BattleEngine::new(
            BattleInitState::new(
                1,
                BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 },
                777,
                units,
            ),
            &data,
        )
        .unwrap();
        let plan = decide_star_mansion_turn_with_star(
            &eng,
            &data,
            BattleSide::TeamB,
            StarMansionFormation::WhiteTigerBurst,
            star,
        );
        assert_eq!(plan.decisions.len(), 10);

        let mut hx_units = player_units(&data);
        hx_units.extend(build_hexagram_sovereign_squad_with_star(
            &data,
            HexagramEncounterKind::DaYouBlaze,
            star,
            BattleSide::TeamB,
            888,
        ));
        let hx_eng = BattleEngine::new(
            BattleInitState::new(
                2,
                BattleContext::PveActivity { activity_id: "hexagram_trials".into(), stage: 1 },
                888,
                hx_units,
            ),
            &data,
        )
        .unwrap();
        let tracker = PlayerTelemetryTracker::new();
        let hx_plan = decide_hexagram_sovereign_turn_with_star(
            &hx_eng,
            &data,
            BattleSide::TeamB,
            &tracker,
            star,
        );
        assert_eq!(hx_plan.decisions.len(), 10);
    }
}
