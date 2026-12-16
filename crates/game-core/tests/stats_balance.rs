use game_core::{
    compute_character_base_stats, compute_character_stats, compute_pet_stats, potential_bonus_pct,
    CharAptitude,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{AffixRoll, EnlightenmentView, EquipSnapshot};

fn make_geared_set(
    data: &GameData,
    grade: Grade,
    gem_level: u8,
    potential_active: bool,
    school: Option<EnlightenmentSchool>,
) -> Vec<EquipSnapshot> {
    let gem_map = [
        (EquipSlot::Weapon, GemKind::Chiyang),
        (EquipSlot::Helmet, GemKind::Xuantie),
        (EquipSlot::Armor, GemKind::Changsheng),
        (EquipSlot::Necklace, GemKind::Xuanling),
        (EquipSlot::Belt, GemKind::Liufeng),
        (EquipSlot::Boots, GemKind::Liufeng),
    ];
    data.equipment
        .slots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let pr = s.primary_ranges.for_grade(grade);
            let sr = s.secondary_ranges.for_grade(grade);
            let gem_kind = gem_map
                .iter()
                .find(|(slot, _)| *slot == s.slot)
                .map(|(_, gk)| *gk);
            let enlightenment = school.map(|sc| {
                let ss = data
                    .enlightenment
                    .schools
                    .iter()
                    .find(|x| x.school == sc)
                    .unwrap();
                let r = ss.ranges.for_grade(grade);
                EnlightenmentView {
                    school: sc,
                    grade,
                    value: (r.min + r.max) / 2,
                }
            });
            EquipSnapshot {
                item_id: (i + 1) as u64,
                item_def_id: String::new(),
                slot: s.slot,
                name: s.name.clone(),
                grade,
                appearance_id: data
                    .default_appearance_for_slot(s.slot)
                    .map(|a| a.id.clone())
                    .unwrap_or_default(),
                identified: true,
                primary_value: (pr.min + pr.max) / 2,
                secondary_value: (sr.min + sr.max) / 2,
                affixes: vec![AffixRoll {
                    affix_id: "affix_hp".into(),
                    value: 200,
                }],
                gem_kind,
                gem_level,
                potential_active,
                activated_war_epoch: potential_active.then_some(1),
                extension_charges: 0,
                burn_active: false,
                burn_war_epoch: None,
                burn_renewal_charges: 0,
                burn_withered_epoch: None,
                enlightenment,
                tradable: grade.is_tradable(),
                equipped: true,
                container: shared_proto::ItemContainer::Equipped,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            }
        })
        .collect()
}

#[test]
fn character_fixed_aptitude_100_and_all_skills_castable_within_mp_pool() {
    let data = GameData::load_embedded().unwrap();
    assert_eq!(CharAptitude::FIXED_100.vit, 100);
    assert_eq!(CharAptitude::FIXED_100.agi, 100);

    for cid in [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi] {
        let base = compute_character_base_stats(&data, cid).unwrap();
        assert!(base.hp >= 1800 && base.hp <= 2600, "unexpected naked hp {:?}: {}", cid, base.hp);
        assert!(base.mp >= 800, "unexpected naked mp {:?}: {}", cid, base.mp);
        let cls = data.class(cid).unwrap();
        for skill in &cls.skills {
            assert!(
                base.mp >= skill.mp_cost * 6,
                "Class {:?} naked MP {} too low for skill {} (cost {})",
                cid,
                base.mp,
                skill.id,
                skill.mp_cost
            );
        }
    }
}

#[test]
fn s_max_pets_mature_faster_than_naked_humans_but_stay_strictly_weaker_than_geared_humans() {
    let data = GameData::load_embedded().unwrap();

    // Naked vs fully-built (Jia gear + gems + class-matched enlightenment) characters across all 4 classes
    let safe_a_set = make_geared_set(&data, Grade::Yi, 6, false, Some(EnlightenmentSchool::Qinglian));
    let pot8_a_set = make_geared_set(&data, Grade::Yi, 8, true, Some(EnlightenmentSchool::Qinglian));
    let apex_tj_set = make_geared_set(&data, Grade::Jia, 10, true, Some(EnlightenmentSchool::Yanyang));
    let apex_xl_set = make_geared_set(&data, Grade::Jia, 10, true, Some(EnlightenmentSchool::Youming));
    let apex_js_set = make_geared_set(&data, Grade::Jia, 10, true, Some(EnlightenmentSchool::Qinglian));
    let apex_lx_set = make_geared_set(&data, Grade::Jia, 10, true, Some(EnlightenmentSchool::Jifeng));

    let naked_tianjian = compute_character_base_stats(&data, ClassId::Tianjian).unwrap();
    let safe_tianjian = compute_character_stats(&data, ClassId::Tianjian, &safe_a_set).unwrap();
    let geared_tianjian = compute_character_stats(&data, ClassId::Tianjian, &apex_tj_set).unwrap();
    let geared_xuanlei = compute_character_stats(&data, ClassId::Xuanlei, &apex_xl_set).unwrap();
    let geared_jishi = compute_character_stats(&data, ClassId::Jishi, &apex_js_set).unwrap();
    let geared_lingxu = compute_character_stats(&data, ClassId::Lingxu, &apex_lx_set).unwrap();
    let pot8_tianjian = compute_character_stats(&data, ClassId::Tianjian, &pot8_a_set).unwrap();

    // Potential Lv8 must substantially exceed safe Lv6 set (+22% main equip stats + 2 extra gem levels)
    assert_eq!(potential_bonus_pct(&data, true, 8), 22.0);
    assert!(pot8_tianjian.patk > safe_tianjian.patk + 120);
    assert!(pot8_tianjian.hp > safe_tianjian.hp + 400);

    // Check all 5 S-max pets:
    // 1) Pure aptitude linear scaling (C < B < A < S)
    // 2) Faster early maturity: S-max attack/tank pet beats NAKED human in its specialty
    // 3) Hard ceiling: EVERY S-max pet is strictly weaker than geared 6-gem human in HP, offense, defense!
    for arch in &data.pets.archetypes {
        let c_stats = compute_pet_stats(&data, &arch.id, arch.aptitude_ranges.ding.max as u16).unwrap();
        let s_stats = compute_pet_stats(&data, &arch.id, arch.aptitude_ranges.jia.max as u16).unwrap();
        assert!(s_stats.hp > c_stats.hp);
        assert!(s_stats.spd > c_stats.spd);

        assert!(
            s_stats.hp < geared_jishi.hp,
            "Pet {} S-max HP {} must be < geared Jishi HP {}",
            arch.id,
            s_stats.hp,
            geared_jishi.hp
        );
        assert!(
            s_stats.patk < geared_tianjian.patk,
            "Pet {} S-max PATK {} must be < geared Tianjian PATK {}",
            arch.id,
            s_stats.patk,
            geared_tianjian.patk
        );
        assert!(
            s_stats.matk < geared_xuanlei.matk,
            "Pet {} S-max MATK {} must be < geared Xuanlei MATK {}",
            arch.id,
            s_stats.matk,
            geared_xuanlei.matk
        );
        assert!(
            s_stats.spd < geared_lingxu.spd,
            "Pet {} S-max SPD {} must be < geared Lingxu SPD {}",
            arch.id,
            s_stats.spd,
            geared_lingxu.spd
        );
    }

    // Verify fast early maturity: S-max burst pet > naked Tianjian PATK, S-max speed support > naked Tianjian SPD,
    // and S-max turtle tank is super slow for anti-corpse-camping!
    let s_chi = compute_pet_stats(&data, "pet_cangyuan_chi", 220).unwrap();
    let s_yunling = compute_pet_stats(&data, "pet_yunling", 220).unwrap();
    let s_turtle = compute_pet_stats(&data, "pet_xuanjia_turtle", 220).unwrap();
    assert!(s_chi.patk > naked_tianjian.patk);
    assert!(s_yunling.spd > naked_tianjian.spd);
    assert!(s_turtle.spd < 260, "Turtle tank must stay ultra-slow (got {})", s_turtle.spd);
}

#[test]
fn enlightenment_2_4_6_resonance_applies_and_removes_cleanly() {
    let data = GameData::load_embedded().unwrap();
    let base_set = make_geared_set(&data, Grade::Yi, 6, false, None);
    let no_enl = compute_character_stats(&data, ClassId::Tianjian, &base_set).unwrap();

    // Apply 2, 4, 6 pieces of Yanyang enlightenment
    let mut set2 = base_set.clone();
    for item in set2.iter_mut().take(2) {
        item.enlightenment = Some(EnlightenmentView {
            school: EnlightenmentSchool::Yanyang,
            grade: Grade::Yi,
            value: 50,
        });
    }
    let st2 = compute_character_stats(&data, ClassId::Tianjian, &set2).unwrap();
    // 2 * 50 direct + 35 (2-piece resonance) = +135 PATK
    assert_eq!(st2.patk, no_enl.patk + 135);
    assert_eq!(st2.crit_pct, no_enl.crit_pct);

    let mut set6 = base_set.clone();
    for item in set6.iter_mut() {
        item.enlightenment = Some(EnlightenmentView {
            school: EnlightenmentSchool::Yanyang,
            grade: Grade::Yi,
            value: 50,
        });
    }
    let st6 = compute_character_stats(&data, ClassId::Tianjian, &set6).unwrap();
    // 6 * 50 direct + 35 (2pc) + 90 (6pc) = +425 PATK; +4 crit_pct (4pc)
    assert_eq!(st6.patk, no_enl.patk + 425);
    assert_eq!(st6.crit_pct, no_enl.crit_pct + 4);
}
