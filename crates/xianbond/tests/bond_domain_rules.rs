use game_data::{ChallengeStar, ClassId, EquipSlot, GameData, GemKind, Grade, NpcPersonality, PetRole};
use shared_proto::{
    CharSnapshot, CombatStats, EquipSnapshot, ForgeSacrificeSnapshot, InventoryView,
    ItemContainer, PetRatingBreakdown, PetSnapshot,
};
use xianbond::*;

fn dummy_char(grade: Option<Grade>, gem_level: u8, burn: bool) -> CharSnapshot {
    let equipment = if let Some(g) = grade {
        [
            EquipSlot::Weapon,
            EquipSlot::Armor,
            EquipSlot::Helmet,
            EquipSlot::Belt,
            EquipSlot::Boots,
            EquipSlot::Necklace,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, slot)| EquipSnapshot {
            item_id: (i + 1) as u64,
            item_def_id: String::new(),
            slot,
            name: format!("测试装{i}"),
            grade: g,
            appearance_id: "app_weapon_qingfeng_sword".into(),
            identified: true,
            primary_value: 100,
            secondary_value: 50,
            affixes: vec![],
            gem_kind: if gem_level > 0 { Some(GemKind::Chiyang) } else { None },
            gem_level,
            potential_active: burn,
            activated_war_epoch: if burn { Some(1) } else { None },
            extension_charges: 0,
            burn_active: burn,
            burn_war_epoch: if burn { Some(1) } else { None },
            burn_renewal_charges: 0,
            burn_withered_epoch: None,
            enlightenment: None,
            tradable: g.is_tradable(),
            equipped: true,
            container: ItemContainer::Bag,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .collect()
    } else {
        vec![]
    };
    let pets = grade
        .map(|g| {
            vec![PetSnapshot {
                pet_id: 99,
                archetype_id: "pet_yunling".into(),
                name: "云灵团".into(),
                role: PetRole::SpeedSupport,
                grade: g,
                aptitude: 90,
                traits: vec![],
                skills: vec![],
                rating_score: 85,
                rating_breakdown: PetRatingBreakdown::default(),
                stats: CombatStats::default(),
                loadout_slot: Some(0),
                generation: 1,
                burn_active: burn,
                burn_war_epoch: if burn { Some(1) } else { None },
                tradable: g.is_tradable(),
            }]
        })
        .unwrap_or_default();

    CharSnapshot {
        char_id: 1,
        name: "云霄道友".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_plain_male".into(),
        appearance: Default::default(),
        unlocked_skills: vec![],
        skill_points_total: 0,
        talents: vec![],
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 20,
        pos_y: 18,
        silver: 1000,
        guild_id: None,
        guild_name: None,
        equipment,
        artifacts: vec![],
        pets,
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: InventoryView::default(),
        forge_sacrifice: ForgeSacrificeSnapshot::default(),
        daily_quotas: vec![],
    }
}

#[test]
fn affinity_stages_and_party_invite_probabilities_are_monotonic() {
    assert_eq!(stage_for_affinity(0), BondStage::Stranger);
    assert_eq!(stage_for_affinity(49), BondStage::Stranger);
    assert_eq!(stage_for_affinity(50), BondStage::Acquaintance);
    assert_eq!(stage_for_affinity(150), BondStage::Friendly);
    assert_eq!(stage_for_affinity(300), BondStage::Companion);
    assert_eq!(stage_for_affinity(550), BondStage::Confidant);
    assert_eq!(stage_for_affinity(800), BondStage::SwornBond);

    let low = evaluate_party_invite(40, NpcPersonality::Warm, 0);
    assert!(!low.accepted);
    assert_eq!(low.probability_pct, 0);

    let p_mid1 = invite_accept_probability_pct(80, NpcPersonality::Scholarly);
    let p_mid2 = invite_accept_probability_pct(220, NpcPersonality::Scholarly);
    assert!(p_mid1 > 0 && p_mid2 > p_mid1 && p_mid2 < 100);

    let hi = evaluate_party_invite(300, NpcPersonality::Aloof, 99);
    assert!(hi.accepted);
    assert_eq!(hi.probability_pct, 100);
}

#[test]
fn daily_ten_npc_talk_quota_enforces_exact_cap_and_repeat_idempotency() {
    let mut talked: Vec<String> = (1..=9).map(|i| format!("npc_{i}")).collect();
    assert!(matches!(
        evaluate_daily_npc_talk(&talked, "npc_3"),
        DailyTalkCheck::RepeatSameNpcToday { used_count: 9, remaining: 1 }
    ));
    assert!(matches!(
        evaluate_daily_npc_talk(&talked, "npc_10"),
        DailyTalkCheck::AllowNew { next_used_count: 10, remaining_after: 0 }
    ));
    talked.push("npc_10".into());
    assert!(matches!(
        evaluate_daily_npc_talk(&talked, "npc_11"),
        DailyTalkCheck::DailyLimitReached { used_count: 10, limit: 10, .. }
    ));
}

#[test]
fn dialogue_random_events_trigger_pk_and_resolve_choices() {
    let data = GameData::load_embedded().unwrap();
    let npc = data.npc("npc_m01_forge_master").unwrap();
    let mut saw_pk = false;
    let mut saw_riddle = false;
    let mut saw_gift = false;
    for seed in 1..200u64 {
        let ev = roll_dialogue_event(npc, "丙", seed);
        match ev.kind {
            NpcEventKind::PkChallenge => {
                saw_pk = true;
                let yes = resolve_dialogue_event_choice(&ev, 1);
                assert!(yes.launch_pk_battle);
                let no = resolve_dialogue_event_choice(&ev, 0);
                assert!(!no.launch_pk_battle);
                assert!(no.affinity_delta > 0);
            }
            NpcEventKind::DaoRiddle => {
                saw_riddle = true;
                let ok = resolve_dialogue_event_choice(&ev, ev.correct_choice_idx.unwrap());
                assert!(ok.affinity_delta >= 20 && ok.silver_reward > 0);
            }
            NpcEventKind::GiftExchange => saw_gift = true,
            _ => {}
        }
    }
    assert!(saw_pk && saw_riddle && saw_gift);
}

#[test]
fn player_rating_alignment_tracks_tiangan_tiers_accurately() {
    let data = GameData::load_embedded().unwrap();
    let novice = align_npc_rating_to_player(&data, &dummy_char(None, 0, false));
    let mid = align_npc_rating_to_player(&data, &dummy_char(Some(Grade::Bing), 4, false));
    let apex = align_npc_rating_to_player(&data, &dummy_char(Some(Grade::Jia), 10, true));

    assert_eq!(novice.star, ChallengeStar::Star1WuMinus);
    assert_eq!(novice.rating_label, "戊-");
    assert!(mid.star > novice.star && mid.star < apex.star);
    assert_eq!(apex.star, ChallengeStar::Star7JiaPlus);
    assert_eq!(apex.rating_label, "甲+");
    assert!(apex.burn_active);
}
