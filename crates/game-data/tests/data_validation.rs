use game_data::{
    validate_game_data, ClassId, FormationPos, GameData, Grade, MedicineCategory, PartyEffectKind,
    TomlBundle,
};

#[test]
fn embedded_game_data_loads_and_passes_all_redlines() {
    let data = GameData::load_embedded().expect("embedded TOML data must pass all redlines");

    // 1. 4 classes, 24 base-1 core skills + fixed bonus build points for branching routes, fixed aptitude 100
    assert_eq!(data.classes.character_base_aptitude, 100);
    assert_eq!(data.classes.default_skill_rank, 1);
    assert_eq!(data.classes.bonus_skill_points, 6);
    assert_eq!(data.classes.classes.len(), 4);
    for cid in [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi] {
        let cls = data.class(cid).expect("class must exist");
        let core_skills = cls.skills.iter().filter(|s| s.required_talent.is_none()).count();
        assert_eq!(core_skills, 6);
        assert!(cls.talents.len() >= 4);
    }

    // 2. 10 maps strictly 50% PVP
    assert_eq!(data.maps.maps.len(), 10);
    assert_eq!(data.maps.maps.iter().filter(|m| m.is_pvp).count(), 5);
    assert_eq!(data.maps.maps.iter().filter(|m| m.conquerable).count(), 5);

    // 3. 24 original tactic artifacts, 10 slots, PVP -1 / PVE 0
    assert_eq!(data.artifacts.artifacts.len(), 24);
    assert_eq!(data.artifacts.max_equipped, 10);
    assert_eq!(data.artifacts.pvp_charge_cost_per_cast, 1);
    assert_eq!(data.artifacts.pve_charge_cost_per_cast, 0);

    // 4. 6 gems, safe 6, 7..=10 potential, S-grade unlimited Taixu Spirit Anchor Jade
    assert_eq!(data.gems.gems.len(), 6);
    assert_eq!(data.gems.max_safe_level, 6);
    assert_eq!(data.gems.max_potential_level, 10);
    assert_eq!(data.gems.spirit_anchor_jade.id, "taixu_spirit_anchor_jade");
    assert_eq!(data.gems.spirit_anchor_jade.grade, Grade::Jia);
    assert!(data.gems.spirit_anchor_jade.grade.is_tradable());
    assert!(data.gems.spirit_anchor_jade.max_extensions.is_none());

    // 5. 7 original daily-capped activities
    assert_eq!(data.activities.activities.len(), 7);
    assert_eq!(data.activity("star_mansions").unwrap().daily_limit, 3);
    assert_eq!(data.activity("hexagram_trials").unwrap().daily_limit, 2);
    assert_eq!(data.activity("five_peaks_purge").unwrap().daily_limit, 1);
    assert_eq!(data.activity("taixu_labyrinth").unwrap().max_banked_charges, 2);
    assert_eq!(data.activity("nine_heavens_tower").unwrap().daily_limit, 10);
    assert_eq!(data.activity("spirit_convoy").unwrap().daily_limit, 3);
    assert_eq!(data.activity("dao_sparring").unwrap().daily_limit, 2);

    // 6. 32 pet archetypes (>= 30), max 5 battle summons, strictly weaker than geared humans
    assert_eq!(data.pets.archetypes.len(), 32);
    assert!(data.pets.archetypes.len() >= data.pets.min_archetypes);
    assert_eq!(data.pets.max_battle_summons, 5);

    // 7. 4 medicine categories, 10/battle, exact resistance decay
    assert_eq!(data.medicines.max_per_battle, 10);
    assert_eq!(data.medicines.same_turn_reduction_pct, vec![0, 0, 25, 50, 75, 100]);
    for cat in [
        MedicineCategory::HealHp,
        MedicineCategory::RestoreMp,
        MedicineCategory::CleanseSeal,
        MedicineCategory::CleanseDebuff,
    ] {
        assert!(data.medicines.medicines.iter().any(|m| m.category == cat));
    }

    // 8. Five-tier Guofeng Grade (戊 < 丁 < 丙 < 乙 < 甲) — tradable from Bing (丙) upward!
    assert_eq!(Grade::all(), [Grade::Wu, Grade::Ding, Grade::Bing, Grade::Yi, Grade::Jia]);
    assert!(!Grade::Wu.is_tradable());
    assert!(!Grade::Ding.is_tradable());
    assert!(Grade::Bing.is_tradable());
    assert!(Grade::Yi.is_tradable());
    assert!(Grade::Jia.is_tradable());
    assert_eq!(Grade::parse_flex("甲"), Some(Grade::Jia));
    assert_eq!(Grade::parse_flex("乙"), Some(Grade::Yi));
    assert_eq!(Grade::parse_flex("丙"), Some(Grade::Bing));
    assert_eq!(Grade::parse_flex("丁"), Some(Grade::Ding));
    assert_eq!(Grade::parse_flex("戊"), Some(Grade::Wu));
    assert_eq!(Grade::parse_flex("S"), Some(Grade::Jia));
    assert_eq!(Grade::parse_flex("D"), Some(Grade::Wu));

    // 8b. Level-free fixed-tier equipment stats + 10% burn + craft-only materials + 36 appearances
    assert!(data.equipment.no_equip_level);
    assert_eq!(data.equipment.burn_rules.burn_stat_bonus_pct, 10.0);
    assert!(data.equipment.burn_rules.withers_after_world_guild_war);
    assert!(data.equipment.craft_rules.craft_and_identify_only);
    assert_eq!(data.equipment.crafting_materials.len(), 10);
    assert!(data.equipment_appearances.appearances.len() >= 300, "expected >= 50 sets (300 pieces), got {}", data.equipment_appearances.appearances.len());
    assert_eq!(data.equipment_appearances.appearances.len(), 312);
    assert_eq!(data.equipment_sets().len(), 52);
    for wt in game_data::WeaponType::all() {
        assert_eq!(data.weapons_by_type(wt).len(), 13, "expected 13 {:?} weapons", wt);
    }
    for slot in game_data::EquipSlot::all() {
        assert_eq!(data.appearances_for_slot(slot).len(), 52);
        let spec = data.equip_slot_spec(slot).unwrap();
        let vals: Vec<u32> = Grade::all().into_iter().map(|g| spec.fixed_primary(g)).collect();
        assert!(vals.windows(2).all(|w| w[0] < w[1]), "fixed primary stats must strictly increase 戊..甲");
    }
    assert_eq!(data.economy.war_epoch_days, 7);
    assert_eq!(data.economy.market_tax_pct, 5);
    assert_eq!(data.economy.gem_economy.target_safe_set_lv1_cost, 192);
    assert!(data.economy.gem_economy.expected_active_weekly_lv1_gems_min >= 192);
    assert!(data.economy.spirit_anchor_jade_budget.target_max_per_active_guild_per_epoch <= 1.0);

    // 10. 5-member party & free formation bidirectional trade-offs
    assert_eq!(data.party_formation.max_party_size, 5);
    assert_eq!(data.party_formation.grid_cols, 5);
    assert_eq!(data.party_formation.grid_rows, 3);
    assert_eq!(data.party_formation.default_effect, PartyEffectKind::Balanced);
    assert!(data.party_formation.allow_duplicate_effects);
    assert!(!data.party_formation.applies_to_pets);
    assert_eq!(data.party_formation.effects.len(), 5);
    assert!(data.party_formation.presets.len() >= 6);
    assert!(data.formation_preset(&data.party_formation.default_preset_id).is_some());
}

#[test]
fn no_third_party_ip_names_in_game_data_tables() {
    let b = TomlBundle::embedded();
    let all_toml = [
        ("classes.toml", b.classes),
        ("equipment.toml", b.equipment),
        ("equipment_appearances.toml", b.equipment_appearances),
        ("gems.toml", b.gems),
        ("enlightenment.toml", b.enlightenment),
        ("artifacts.toml", b.artifacts),
        ("maps.toml", b.maps),
        ("activities.toml", b.activities),
        ("pets.toml", b.pets),
        ("medicines.toml", b.medicines),
        ("economy_model.toml", b.economy),
        ("party_formation.toml", b.party_formation),
        ("AGENTS.MD", include_str!("../../../AGENTS.MD")),
        ("features/gameplay/equipment-and-economy/index.md", include_str!("../../../features/gameplay/equipment-and-economy/index.md")),
    ];
    fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }
    // Hashed external title blocklist (zero plaintext brand strings stored in repo)
    let forbidden_hashes: &[u64] = &[
        0xaad58ca641a32c4a,
        0xd7b64e5fbf250180,
        0xcd0181bdea7790ce,
    ];
    let forbidden = [
        "三十六天罡", "天罡", "十二生肖", "生肖",
        "镇魔", "灵墟", "扫塔", "锁妖塔", "大雁塔", "长安", "龙宫",
        "晶清", "玉清诀", "罗汉金钟", "慈航", "四海升平", "破血狂攻", "弱点击破",
        "烽火连城", "笑里藏刀", "水清诀", "冰清诀", "流云诀", "凝滞术", "野兽之力",
        "放下屠刀", "光辉之甲", "破甲术", "圣灵之甲", "命归术", "起死回生", "河东狮吼",
        "失心", "定身符", "离魂", "三昧真火", "灵动九天", "金刚护法", "后发制人",
        "剑侠客", "龙太子", "玄彩娥", "泡泡", "大海龟", "五龙", "金创", "九转还魂",
    ];
    for (file, content) in all_toml {
        let chars: Vec<(usize, char)> = content.char_indices().collect();
        for win in [2usize, 4usize] {
            for i in 0..chars.len().saturating_sub(win.saturating_sub(1)) {
                let start = chars[i].0;
                let end = if i + win < chars.len() { chars[i + win].0 } else { content.len() };
                let h = fnv1a64(&content.as_bytes()[start..end]);
                assert!(
                    !forbidden_hashes.contains(&h),
                    "Copyright/IP hygiene violation: forbidden third-party brand term detected in {file}"
                );
            }
        }
        for term in forbidden {
            assert!(
                !content.contains(term),
                "Copyright/IP hygiene violation: forbidden third-party term '{term}' found in {file}"
            );
        }
    }
}

#[test]
fn rejects_non_50_percent_pvp_maps() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.maps.maps[1].is_pvp = true;
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "maps.toml" && e.message.contains("50%")));
}

#[test]
fn rejects_equipment_grade_inversion() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.equipment.slots[0].primary_ranges.bing.max = data.equipment.slots[0].primary_ranges.yi.min;
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "equipment.toml" && e.message.contains("inversion")));
}

#[test]
fn rejects_equipment_same_tier_stat_variance_or_non_10pct_burn() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.equipment.slots[0].primary_ranges.yi.max = data.equipment.slots[0].primary_ranges.yi.min + 5;
    data.equipment.burn_rules.burn_stat_bonus_pct = 15.0;
    data.equipment.no_equip_level = false;
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "equipment.toml" && e.message.contains("min == max")));
    assert!(errs.iter().any(|e| e.table == "equipment.toml" && e.message.contains("10.0%")));
    assert!(errs.iter().any(|e| e.table == "equipment.toml" && e.message.contains("no_equip_level")));
}

#[test]
fn rejects_pet_stronger_than_geared_human() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pets.archetypes[3].role_multipliers.patk = 2.5;
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "pets.toml" && e.message.contains("exceeds")));
}

#[test]
fn rejects_invalid_medicine_decay_or_cap() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.medicines.max_per_battle = 12;
    data.medicines.same_turn_reduction_pct = vec![0, 25, 50, 75, 100];
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "medicines.toml" && e.message.contains("max_per_battle")));
    assert!(errs.iter().any(|e| e.table == "medicines.toml" && e.message.contains("same_turn_reduction_pct")));
}

#[test]
fn rejects_invalid_skill_rank_or_zero_daily_limit_or_non_s_jade() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.classes.default_skill_rank = 0;
    data.classes.bonus_skill_points = 0;
    data.activities.activities[0].daily_limit = 0;
    data.gems.spirit_anchor_jade.grade = Grade::Yi;
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "classes.toml" && e.message.contains("default_skill_rank")));
    assert!(errs.iter().any(|e| e.table == "classes.toml" && e.message.contains("bonus_skill_points")));
    assert!(errs.iter().any(|e| e.table == "activities.toml" && e.message.contains("daily_limit")));
    assert!(errs.iter().any(|e| e.table == "gems.toml" && e.message.contains("Grade::Jia")));
}

#[test]
fn rejects_broken_economy_invariants() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.economy.spirit_anchor_jade_budget.target_max_per_active_guild_per_epoch = 5.0;
    data.economy.salvage_and_craft.craft_grade_weight_jia = 10; // sum becomes 108 != 100
    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "economy_model.toml" && e.message.contains("scarce")));
    assert!(errs.iter().any(|e| e.table == "economy_model.toml" && e.message.contains("sum to 100")));
}

#[test]
fn rejects_party_formation_free_stat_or_pet_or_overlap_violations() {
    // 1. Removing negative trade-off from Offense / DamageReduction / Speed / Vitality must fail
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    for spec in &mut data.party_formation.effects {
        match spec.id {
            PartyEffectKind::Offense => spec.dmg_taken_pct = 0,
            PartyEffectKind::DamageReduction => spec.dmg_dealt_pct = 0,
            PartyEffectKind::Speed => {
                spec.spd_pct = 5; // fails to clear +/-5% speed jitter
                spec.hp_pct = 0;
            }
            PartyEffectKind::Vitality => spec.spd_pct = 0,
            PartyEffectKind::Balanced => {}
        }
    }
    data.party_formation.applies_to_pets = true;
    data.party_formation.presets[0].positions[1] = data.party_formation.presets[0].positions[0];
    data.party_formation.presets[1].positions[0] = FormationPos::new(5, 0);

    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("offense")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("damage_reduction")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("speed")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("vitality")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("applies_to_pets")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("overlapping")));
    assert!(errs.iter().any(|e| e.table == "party_formation.toml" && e.message.contains("out-of-bounds")));
}

#[test]
fn weapon_type_redline_rejects_non_four_type_and_missing_weapon_types() {
    let mut data = GameData::load_embedded().expect("embedded");
    let w = data
        .equipment_appearances
        .appearances
        .iter_mut()
        .find(|a| a.slot == game_data::EquipSlot::Weapon)
        .expect("weapon appearance");
    w.visual_preset = "staff".into();
    let errs = validate_game_data(&data).expect_err("must reject staff visual_preset on weapon");
    assert!(
        errs.iter().any(|e| e.table == "equipment_appearances.toml" && e.message.contains("incompatible")),
        "expected incompatible weapon_type error, got {errs:?}"
    );

    let mut data2 = GameData::load_embedded().expect("embedded");
    let w2 = data2
        .equipment_appearances
        .appearances
        .iter_mut()
        .find(|a| a.slot == game_data::EquipSlot::Weapon)
        .expect("weapon appearance");
    w2.weapon_type = None;
    let errs2 = validate_game_data(&data2).expect_err("must reject missing weapon_type");
    assert!(
        errs2.iter().any(|e| e.table == "equipment_appearances.toml" && e.message.contains("weapon_type")),
        "expected missing weapon_type error, got {errs2:?}"
    );

    let mut data3 = GameData::load_embedded().expect("embedded");
    let armor = data3
        .equipment_appearances
        .appearances
        .iter_mut()
        .find(|a| a.slot == game_data::EquipSlot::Armor)
        .expect("armor appearance");
    armor.weapon_type = Some(game_data::WeaponType::Sword);
    let errs3 = validate_game_data(&data3).expect_err("must reject weapon_type on armor");
    assert!(
        errs3.iter().any(|e| e.table == "equipment_appearances.toml" && e.message.contains("Non-weapon")),
        "expected non-weapon error, got {errs3:?}"
    );
}
