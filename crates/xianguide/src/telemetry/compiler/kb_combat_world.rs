//! Rule-KB emitters for Pets/Skills/L01 Realm, Artifacts/Medicines, Party Formation,
//! Daily Activities, and World Safe/PVP Maps.

use game_data::GameData;

use crate::telemetry::compiler::make_card;
use crate::telemetry::rule_kb_export::TypedRuleCard;

pub fn emit_pet_and_realm_rules(data: &GameData, fp: &str, out: &mut Vec<TypedRuleCard>) {
    let pr = &data.pet_realm;
    let cr = &pr.capture_rules;
    let rf = &data.pets.rating_formula;
    let jia_band = data
        .pets
        .archetypes
        .first()
        .map(|a| (a.aptitude_ranges.jia.min, a.aptitude_ranges.jia.max))
        .unwrap_or((u32::from(rf.aptitude_min), u32::from(rf.aptitude_max)));
    out.push(make_card(
        "kb:pet:aptitude_and_human_ratio_rule".into(),
        fp,
        "ch4_pets",
        "ch4_02_pet_wash_aptitude",
        "pet_balance",
        "召唤兽无装备高天资与完全体属性定位".into(),
        "aptitude_range_and_endgame_ratio",
        format!(
            "aptitude={}..{},human_base={},target_ratio_vs_geared_human=~0.70,hard_cap={:.2}",
            rf.aptitude_min,
            rf.aptitude_max,
            data.classes.character_base_aptitude,
            data.pets.max_ratio_vs_geared_human
        ),
        Some("pet_has_no_equipment_gems_enlightenment == true".into()),
        Some(format!(
            "jia={}..{},burn=+{:.0}%",
            jia_band.0, jia_band.1, data.pets.burn_stat_bonus_pct
        )),
    ));
    out.push(make_card(
        "kb:pet:roster_and_capture_curve".into(),
        fp,
        "ch4_pets",
        "ch4_01_pet_realm_capture",
        "pet_realm",
        "万兽仙境抓捕曲线与出战上限".into(),
        "capture_rate_formula_and_caps",
        format!(
            "base={}bps,low_hp_max={}bps,ctrl={}bps,clamp=[{},{}]bps",
            cr.base_rate_full_hp_bps,
            cr.max_low_hp_bonus_bps,
            cr.control_status_bonus_bps,
            cr.min_rate_bps,
            cr.max_rate_bps
        ),
        Some(format!(
            "hourly_require_victory == {} && map == '{}'",
            pr.hourly_spawn.require_victory_for_capture, pr.map_id
        )),
        Some(format!(
            "max_loadout={},max_battle_summons={},pity_steps={}",
            data.pets.max_loadout_slots,
            data.pets.max_battle_summons,
            pr.hidden_encounter.pity_steps
        )),
    ));
    for (id, atk, def) in [
        ("perception_vs_stealth", "感知", "隐身"),
        ("exorcism_vs_ghost", "驱鬼", "鬼魂"),
        ("judgment_vs_revive", "审判", "神佑"),
        ("shield_break_vs_shield", "破势/破盾", "护盾"),
    ] {
        out.push(make_card(
            format!("kb:pet:counter_chain:{id}"),
            fp,
            "ch4_pets",
            "ch4_03_pet_book_and_fuse",
            "pet_counter_chain",
            atk.into(),
            "counters",
            def.into(),
            Some("pet_combat_active == true".into()),
            None,
        ));
    }
    for pet in &data.pets.archetypes {
        out.push(make_card(
            format!("kb:pet:archetype:{}", pet.id),
            fp,
            "ch4_pets",
            "ch4_01_pet_realm_capture",
            "pet_archetype",
            pet.name.clone(),
            "has_role_and_innate_skill",
            format!("{:?}/special={}", pet.role, pet.innate_special_skill.as_deref().unwrap_or("none")),
            None,
            Some(format!("jia_aptitude={}..{}", pet.aptitude_ranges.jia.min, pet.aptitude_ranges.jia.max)),
        ));
    }
    for fam in &data.pet_skills.general_families {
        out.push(make_card(
            format!("kb:pet:skill_general:{}", fam.family_id),
            fp,
            "ch4_pets",
            "ch4_03_pet_book_and_fuse",
            "pet_skill_general",
            format!("{}/{}", fam.low.name, fam.high.name),
            "low_to_high_upgrade_pair",
            format!("{:?}/{:?}", fam.category, fam.trigger),
            None,
            Some(format!("low_pct={:.1}%,high_pct={:.1}%", fam.low.primary_pct, fam.high.primary_pct)),
        ));
    }
    for sp in &data.pet_skills.special_skills {
        out.push(make_card(
            format!("kb:pet:skill_special:{}", sp.id),
            fp,
            "ch4_pets",
            "ch4_03_pet_book_and_fuse",
            "pet_skill_special",
            sp.name.clone(),
            "special_pet_skill",
            format!("native={}", sp.native_archetypes.join(",")),
            None,
            Some(format!("primary_pct={:.1}%,chance={:.1}%", sp.primary_pct, sp.chance_pct)),
        ));
    }
}

pub fn emit_artifact_and_medicine_rules(data: &GameData, fp: &str, out: &mut Vec<TypedRuleCard>) {
    let a = &data.artifacts;
    out.push(make_card(
        "kb:artifact:charge_and_recharge_rules".into(),
        fp,
        "ch5_artifacts",
        "ch5_01_equip_artifact_dock",
        "artifact_rule",
        "法器10槽与PVE/PVP充能".into(),
        "charge_cost_and_grade_recharge",
        format!(
            "pve_cost={},pvp_cost={},recharge=[{},{},{},{},{}]",
            a.pve_charge_cost_per_cast,
            a.pvp_charge_cost_per_cast,
            a.recharge_by_grade.wu,
            a.recharge_by_grade.ding,
            a.recharge_by_grade.bing,
            a.recharge_by_grade.yi,
            a.recharge_by_grade.jia
        ),
        Some("pve_cost == 0 && pvp_cost == 1".into()),
        Some(format!("max_equipped={},max_charges={}", a.max_equipped, a.max_charges)),
    ));
    for art in &a.artifacts {
        out.push(make_card(
            format!("kb:artifact:spec:{}", art.id),
            fp,
            "ch5_artifacts",
            "ch5_01_equip_artifact_dock",
            "artifact_spec",
            art.name.clone(),
            "artifact_tactic_profile",
            format!("{:?}/{}", art.category, art.tactic_role),
            Some(format!("rage >= {}", art.rage_cost)),
            Some(format!("rage_cost={},power={:.0}%,dur={}", art.rage_cost, art.power_pct, art.duration_turns)),
        ));
    }
    let m = &data.medicines;
    out.push(make_card(
        "kb:medicine:resistance_ladder".into(),
        fp,
        "ch5_artifacts",
        "ch5_03_med_and_artifact_drill",
        "medicine_rule",
        "同回合抗药性阶梯".into(),
        "same_turn_efficacy_reduction",
        format!("{:?}%", m.same_turn_reduction_pct),
        Some(format!("same_turn_free_uses == {}", m.same_turn_free_uses)),
        Some(format!("max_per_battle={}", m.max_per_battle)),
    ));
    out.push(make_card(
        "kb:combat:revive_anti_heal_rule".into(),
        fp,
        "ch5_artifacts",
        "ch5_03_med_and_artifact_drill",
        "combat_status_rule",
        "倒地复活重伤与医疗衰减".into(),
        "revive_applies_non_stacking_resettable_anti_heal",
        "revive_anti_heal_turns=3,stacking=false,resettable=true,heal_reduction_pct=70".into(),
        Some("unit_revived_from_downed == true || status == 'anti_heal'".into()),
        Some("turns=3,heal_mult=0.30,applies_to=skill+artifact+medicine+revive_hp".into()),
    ));
}

pub fn emit_formation_daily_map_rules(data: &GameData, fp: &str, out: &mut Vec<TypedRuleCard>) {
    let pf = &data.party_formation;
    out.push(make_card(
        "kb:formation:grid_and_pet_exemption".into(),
        fp,
        "ch6_formation",
        "ch6_01_party_and_formation",
        "party_formation",
        "5x3自由站位与阵效宠物豁免".into(),
        "formation_grid_constraints",
        format!("{}x{},applies_to_pets={}", pf.grid_cols, pf.grid_rows, pf.applies_to_pets),
        Some("applies_to_pets == false".into()),
        Some(format!("max_party_size={}", pf.max_party_size)),
    ));
    for eff in &pf.effects {
        out.push(make_card(
            format!("kb:formation:effect:{:?}", eff.id).to_lowercase(),
            fp,
            "ch6_formation",
            "ch6_01_party_and_formation",
            "party_formation",
            eff.name.clone(),
            "bidirectional_tradeoff",
            format!(
                "dmg_dealt={:+}%,dmg_taken={:+}%,spd={:+}%,hp={:+}%",
                eff.dmg_dealt_pct, eff.dmg_taken_pct, eff.spd_pct, eff.hp_pct
            ),
            Some("unit_is_hero == true".into()),
            None,
        ));
    }
    for act in &data.activities.activities {
        out.push(make_card(
            format!("kb:daily:activity:{}", act.id),
            fp,
            "ch7_daily_pvp",
            "ch7_01_nine_heavens_tower",
            "daily_activity",
            act.name.clone(),
            "quota_and_pvp_scope",
            format!(
                "daily={},bank={},fail_consumes={},pvp_only={}",
                act.daily_limit, act.max_banked_charges, act.failure_consumes_quota, act.pvp_maps_only
            ),
            None,
            Some(format!("party={}..{}", act.min_party_size, act.max_party_size)),
        ));
    }
    for map in &data.maps.maps {
        out.push(make_card(
            format!("kb:world:map:{}", map.id),
            fp,
            "ch7_daily_pvp",
            "ch7_03_world_pvp_territory",
            "world_map",
            format!("{}({})", map.name, map.id),
            "safety_and_conquest_flag",
            format!("is_pvp={},conquerable={}", map.is_pvp, map.conquerable),
            None,
            None,
        ));
    }
}
