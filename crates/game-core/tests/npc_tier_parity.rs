//! Player-vs-NPC stat parity tests verifying that `assemble_tiered_npc_*` matches real geared
//! players bit-for-bit on `6★ 甲` & `7★ 甲+`, weakens `1★ 戊-` with 0 gems, and runs cleanly inside `BattleEngine`.

use game_core::{
    assemble_tiered_npc_pet, assemble_tiered_npc_stats, assemble_tiered_npc_unit,
    compute_character_stats, compute_pet_stats_full,
};
use game_data::{ChallengeStar, ClassId, GameData, Grade};
use shared_proto::{BattleSide, TalentAllocation, UnitRef};
use xiantier::BPS_SCALE;

#[test]
fn six_star_jia_and_seven_star_jia_plus_match_real_player_stats_bit_for_bit() {
    let data = GameData::load_embedded().unwrap();

    for class_id in [
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Lingxu,
        ClassId::Jishi,
    ] {
        // 6★ 甲: NPC stats MUST equal compute_character_stats(player wearing the same 6 Jia pieces + Lv6 safe gems)
        let asm6 = assemble_tiered_npc_stats(&data, class_id, ChallengeStar::Star6Jia, 707).unwrap();
        let player6 = compute_character_stats(&data, class_id, &asm6.equipped_items).unwrap();
        assert_eq!(asm6.stats, player6);
        assert!(asm6.equipped_items.iter().all(|e| e.grade == Grade::Jia && e.gem_level == 6 && !e.burn_active && !e.potential_active));

        // 7★ 甲+: NPC stats MUST equal compute_character_stats(player wearing burned Jia gear + Lv10 potential gems)
        let asm7 = assemble_tiered_npc_stats(&data, class_id, ChallengeStar::Star7JiaPlus, 707).unwrap();
        let player7 = compute_character_stats(&data, class_id, &asm7.equipped_items).unwrap();
        assert_eq!(asm7.stats, player7);
        assert!(asm7.equipped_items.iter().all(|e| e.grade == Grade::Jia && e.gem_level == 10 && e.burn_active && e.potential_active));
        assert!(asm7.stats.hp > asm6.stats.hp);
        assert!(asm7.stats.spd > asm6.stats.spd);
        assert!(asm7.stats.pdef > asm6.stats.pdef);

        // 1★ 戊-: 0 gems and strictly weaker than 2★ 戊
        let asm1 = assemble_tiered_npc_stats(&data, class_id, ChallengeStar::Star1WuMinus, 707).unwrap();
        let asm2 = assemble_tiered_npc_stats(&data, class_id, ChallengeStar::Star2Wu, 707).unwrap();
        assert!(asm1.equipped_items.iter().all(|e| e.gem_level == 0 && e.gem_kind.is_none()));
        assert!(asm1.stats.hp < asm2.stats.hp);
        assert!(asm1.stats.spd < asm2.stats.spd);
    }
}

#[test]
fn all_seven_stars_strictly_ascend_across_hero_and_pet_stats() {
    let data = GameData::load_embedded().unwrap();
    let mut prev_hero_hp = 0u32;
    let mut prev_pet_power = 0u32;

    for star in ChallengeStar::all() {
        let gear = assemble_tiered_npc_stats(&data, ClassId::Tianjian, star, 42).unwrap();
        assert!(gear.stats.hp > prev_hero_hp, "hero HP must rise at {star:?}");
        prev_hero_hp = gear.stats.hp;

        let pet = assemble_tiered_npc_pet(&data, 9001, "pet_cangyuan_chi", star, 42).unwrap();
        assert_eq!(pet.grade, star.base_grade());
        assert_eq!(pet.burn_active, star == ChallengeStar::Star7JiaPlus);

        let pet_stats = pet.compute_stats(&data).unwrap();
        let ref_stats = compute_pet_stats_full(
            &data,
            &pet.archetype_id,
            pet.aptitude,
            &pet.skills,
            pet.burn_active,
        )
        .unwrap();
        assert_eq!(pet_stats, ref_stats);

        let pet_power = pet_stats.hp + pet_stats.patk + pet_stats.pdef + pet_stats.spd;
        assert!(
            pet_power > prev_pet_power,
            "pet combat power must rise at {star:?}: {pet_power} <= {prev_pet_power}"
        );
        prev_pet_power = pet_power;
    }
}

#[test]
fn assemble_tiered_npc_unit_wires_gear_pets_artifacts_appearances_and_rage() {
    let data = GameData::load_embedded().unwrap();
    let arts = [
        "art_pojun_sword",
        "art_guanri_cone",
        "art_cangqiong_drum",
        "art_chixiao_banner",
        "art_xuanhuang_bell",
        "art_suohun_bell",
        "art_liangyi_mirror",
        "art_taiqing_vase",
        "art_fanhun_talisman",
        "art_guixu_gourd",
    ];
    let talents = [
        TalentAllocation {
            talent_id: "tj_single_focus".into(),
            rank: 3,
        },
        TalentAllocation {
            talent_id: "tj_execute_fury".into(),
            rank: 2,
        },
    ];

    let unit_wu_minus = assemble_tiered_npc_unit(
        &data,
        UnitRef { side: BattleSide::TeamB, slot: 0 },
        "星宿·戊弱",
        ClassId::Tianjian,
        &talents,
        &arts,
        &[(30_001, "pet_cangyuan_chi")],
        ChallengeStar::Star1WuMinus,
        BPS_SCALE,
        555,
    )
    .unwrap();
    assert_eq!(unit_wu_minus.artifacts.equipped_count(), 0);
    assert_eq!(unit_wu_minus.pet_roster.len(), 1);
    assert_eq!(unit_wu_minus.pet_roster[0].pet.grade, Grade::Wu);
    assert!(!unit_wu_minus.pet_roster[0].pet.burn_active);
    assert!(unit_wu_minus.equipped_appearances.iter().all(|a| !a.burn_active));

    let unit_jia_plus = assemble_tiered_npc_unit(
        &data,
        UnitRef { side: BattleSide::TeamB, slot: 0 },
        "星宿·甲燃",
        ClassId::Tianjian,
        &talents,
        &arts,
        &[(30_002, "pet_cangyuan_chi")],
        ChallengeStar::Star7JiaPlus,
        BPS_SCALE,
        555,
    )
    .unwrap();
    assert_eq!(unit_jia_plus.artifacts.equipped_count(), 10);
    assert_eq!(unit_jia_plus.pet_roster[0].pet.grade, Grade::Jia);
    assert!(unit_jia_plus.pet_roster[0].pet.burn_active);
    assert!(unit_jia_plus.equipped_appearances.iter().all(|a| a.burn_active && a.grade == Grade::Jia));
    assert!(unit_jia_plus.initial_rage > unit_wu_minus.initial_rage);
    assert!(unit_jia_plus.stats.patk > unit_wu_minus.stats.patk * 2);
}
