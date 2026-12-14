//! Rule-KB emitters for Classes/Talents, XianLife Vigor/Recipes, Equipment/Appearances,
//! Gems/Potential/Anchor Jade, and Enlightenment Schools.

use game_data::GameData;

use crate::telemetry::compiler::{make_card, LifeRecipesToml, LifeSkillsToml};
use crate::telemetry::rule_kb_export::TypedRuleCard;

pub fn emit_class_rules(data: &GameData, fp: &str, out: &mut Vec<TypedRuleCard>) {
    for c in &data.classes.classes {
        let cid = format!("{:?}", c.id).to_lowercase();
        out.push(make_card(
            format!("kb:class:{cid}:passive"),
            fp,
            "ch1_sect",
            "ch1_02_select_sect",
            "class_sect",
            c.name.clone(),
            "has_innate_passive",
            format!("{}({})", c.passive.name, c.role_label),
            Some(format!("class_id == '{cid}'")),
            Some(format!(
                "spd+{:.1}%,crit+{:.1}%,mcombo+{:.1}%,heal+{:.1}%,survive_once={}",
                c.passive.speed_bonus_pct,
                c.passive.crit_bonus_pct,
                c.passive.magic_combo_pct,
                c.passive.heal_bonus_pct,
                c.passive.survive_fatal_once
            )),
        ));
        for sk in &c.skills {
            out.push(make_card(
                format!("kb:class:{cid}:skill:{}", sk.id),
                fp,
                "ch1_sect",
                "ch1_03_allocate_talent",
                "class_skill",
                format!("{}:{}", c.name, sk.name),
                "skill_profile",
                format!("{:?}/{:?}", sk.kind, sk.target),
                sk.required_talent
                    .as_ref()
                    .map(|t| format!("requires_talent == '{t}'")),
                Some(format!(
                    "mp={},power={:.0}%,hits={},spd_factor={:.2},rest_after={}",
                    sk.mp_cost, sk.power_pct, sk.hits, sk.speed_factor, sk.rest_after_use
                )),
            ));
        }
        for tl in &c.talents {
            out.push(make_card(
                format!("kb:class:{cid}:talent:{}", tl.id),
                fp,
                "ch1_sect",
                "ch1_03_allocate_talent",
                "class_talent",
                format!("{}:{}", c.name, tl.name),
                "talent_branch",
                tl.branch.clone(),
                if tl.exclusive_with.is_empty() {
                    None
                } else {
                    Some(format!("exclusive_with={}", tl.exclusive_with.join(",")))
                },
                Some(format!("max_rank={}", tl.max_rank)),
            ));
        }
    }
}

pub fn emit_life_rules(
    life: &LifeSkillsToml,
    recipes: &LifeRecipesToml,
    fp: &str,
    out: &mut Vec<TypedRuleCard>,
) {
    out.push(make_card(
        "kb:life:vigor_bounds".into(),
        fp,
        "ch2_life",
        "ch2_02_vigor_economy",
        "life_vigor",
        "精力池".into(),
        "combat_only_recovery",
        format!(
            "starter={},offline_regen={}",
            life.vigor.starter, life.vigor.offline_regen_per_hour
        ),
        Some("offline_regen_per_hour == 0".into()),
        Some(format!("min={},max={}", life.vigor.min, life.vigor.max)),
    ));
    out.push(make_card(
        "kb:life:profession_respec".into(),
        fp,
        "ch2_life",
        "ch2_01_choose_profession",
        "life_profession",
        "生活职业单修".into(),
        "single_profession_and_respec_cost",
        format!("max_active={}", life.profession.max_active_professions),
        Some(format!(
            "clear_season_score_on_respec == {}",
            life.profession.clear_season_score_on_respec
        )),
        Some(format!(
            "cooldown_days={},silver_cost={},rank_cap_bps={}",
            life.profession.respec_cooldown_days,
            life.profession.respec_silver_cost,
            life.ranking.hard_cap_bps
        )),
    ));
    out.push(make_card(
        "kb:life:vigor_talisman".into(),
        fp,
        "ch2_life",
        "ch2_02_vigor_economy",
        "life_vigor",
        life.vigor.talisman.item_def_id.clone(),
        "converts_vigor_with_friction",
        format!("restore_vigor={}", life.vigor.talisman.restore_vigor),
        Some(format!("grants_life_score == {}", life.vigor.talisman.grants_life_score)),
        Some(format!(
            "craft_vigor={},craft_silver={},daily_limit={}",
            life.vigor.talisman.craft_vigor_cost,
            life.vigor.talisman.craft_silver_cost,
            life.vigor.talisman.daily_use_limit
        )),
    ));
    for br in &life.vigor.battle_rules {
        out.push(make_card(
            format!("kb:life:vigor_battle:{}", br.battle_kind),
            fp,
            "ch2_life",
            "ch2_02_vigor_economy",
            "life_vigor",
            br.battle_kind.clone(),
            "vigor_delta_on_battle_outcome",
            format!("win+{} / loss-{}", br.win_gain, br.loss_penalty),
            Some("battle_finished == true".into()),
            Some(format!("win_gain={},loss_penalty={}", br.win_gain, br.loss_penalty)),
        ));
    }
    for r in &recipes.recipes {
        out.push(make_card(
            format!("kb:life:recipe:{}", r.id),
            fp,
            "ch2_life",
            "ch2_03_first_craft",
            "life_recipe",
            format!("{}:{}", r.profession, r.name),
            "requires_vigor_and_silver",
            r.action.clone(),
            Some(format!("allow_double_yield == {}", r.allow_double_yield)),
            Some(format!("vigor={},silver={}", r.vigor_cost, r.silver_cost)),
        ));
    }
}

pub fn emit_equip_gem_enlighten_rules(data: &GameData, fp: &str, out: &mut Vec<TypedRuleCard>) {
    let eq = &data.equipment;
    out.push(make_card(
        "kb:equip:grade_affixes_and_craft".into(),
        fp,
        "ch3_equip",
        "ch3_01_craft_and_identify",
        "equipment",
        "天干五品与无等级装备".into(),
        "grade_affix_ladder",
        format!(
            "wu={},ding={},bing={},yi={},jia={}",
            eq.grade_affix_counts.wu,
            eq.grade_affix_counts.ding,
            eq.grade_affix_counts.bing,
            eq.grade_affix_counts.yi,
            eq.grade_affix_counts.jia
        ),
        Some(format!(
            "no_equip_level == {} && craft_and_identify_only == {}",
            eq.no_equip_level, eq.craft_rules.craft_and_identify_only
        )),
        Some(format!(
            "craft_silver={},identify_silver={}",
            eq.craft_rules.craft_cost_silver, eq.craft_rules.identify_cost_silver
        )),
    ));
    out.push(make_card(
        "kb:equip:burn_soul_rule".into(),
        fp,
        "ch3_equip",
        "ch3_05_enlightenment_and_burn",
        "equipment_burn",
        "装备燃魂".into(),
        "bonus_and_guild_war_wither",
        format!("+{:.0}% / renewal={}", eq.burn_rules.burn_stat_bonus_pct, eq.burn_rules.renewal_elixir_name),
        Some(format!("withers_after_world_guild_war == {}", eq.burn_rules.withers_after_world_guild_war)),
        Some(format!("burn_stat_bonus_pct={:.1}", eq.burn_rules.burn_stat_bonus_pct)),
    ));
    for slot in &eq.slots {
        out.push(make_card(
            format!("kb:equip:slot:{:?}", slot.slot).to_lowercase(),
            fp,
            "ch3_equip",
            "ch3_01_craft_and_identify",
            "equipment_slot",
            slot.name.clone(),
            "slot_primary_secondary_stats",
            format!("{:?}+{:?}", slot.primary_stat, slot.secondary_stat),
            None,
            Some(format!(
                "jia_primary={}..{},jia_secondary={}..{}",
                slot.primary_ranges.jia.min, slot.primary_ranges.jia.max,
                slot.secondary_ranges.jia.min, slot.secondary_ranges.jia.max
            )),
        ));
    }
    let g = &data.gems;
    for pot in &g.potential_bonus_pct_by_level {
        out.push(make_card(
            format!("kb:gem:potential_lv{}", pot.gem_level),
            fp,
            "ch3_equip",
            "ch3_04_gem_synth_and_socket",
            "gem_potential",
            format!("{}级潜能宝石", pot.gem_level),
            "grants_extra_main_stat_pct_with_anchor_protection",
            format!("+{:.0}% ({})", pot.extra_main_stat_pct, g.spirit_anchor_jade.name),
            Some(format!("gem_level > {}", g.max_safe_level)),
            Some(format!(
                "extra_main_stat_pct={:.1},safe_max={},potential_max={}",
                pot.extra_main_stat_pct, g.max_safe_level, g.max_potential_level
            )),
        ));
    }
    for gem in &g.gems {
        out.push(make_card(
            format!("kb:gem:spec:{}", gem.id),
            fp,
            "ch3_equip",
            "ch3_04_gem_synth_and_socket",
            "gem_spec",
            gem.name.clone(),
            "adds_stat_per_level",
            format!("{:?}+{}", gem.stat, gem.value_per_level),
            Some(format!("allowed_slots={:?}", gem.allowed_slots)),
            Some(format!("synth_ratio={},tradable_min_lv={}", g.synth_ratio, g.tradable_min_level)),
        ));
    }
    for sch in &data.enlightenment.schools {
        let res_str = sch
            .resonances
            .iter()
            .map(|r| format!("{}pc:{:?}+{}", r.pieces, r.stat, r.bonus_value))
            .collect::<Vec<_>>()
            .join(",");
        out.push(make_card(
            format!("kb:enlighten:{}", sch.id),
            fp,
            "ch3_equip",
            "ch3_05_enlightenment_and_burn",
            "enlightenment",
            sch.name.clone(),
            "school_resonance_tiers",
            res_str,
            None,
            Some(format!("jia_range={}..{}", sch.ranges.jia.min, sch.ranges.jia.max)),
        ));
    }
}
