//! SFT sample emitters for Guide Walkthroughs, Classes/Skills/Talents, XianLife Vigor/Recipes,
//! Equipment/Appearances, Gems/Potential/Anchor Jade, and Enlightenment/Burn Rules.

use game_data::{GameData, Grade};

use crate::spec::GuideSpec;
use crate::telemetry::compiler::{make_sample, LifeRecipesToml, LifeSkillsToml};
use crate::telemetry::rule_kb_export::GuideReasoningSample;

pub fn emit_step_walkthrough_samples(
    spec: &GuideSpec,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    for st in &spec.steps {
        let cli = format!(
            "{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"guide\",\"step-info\",\"--step\",\"{}\"]}}",
            st.id
        );
        out.push(make_sample(
            format!("step:walkthrough:{}", st.id),
            fp,
            &st.chapter_id,
            &st.id,
            format!("新手全流程指引 · {}：{}", st.title, st.why_it_matters_zh),
            format!("新手指引步骤「{}」的核心目标与前置机制是什么？", st.title),
            format!("如果跳过步骤「{}」直接进入下一章节会错过哪些关键机制？", st.title),
            format!("依据 newbie_guide.toml，本步目标为「{}」，核心机制：{}。", st.objective_zh, st.why_it_matters_zh),
            st.objective_zh.clone(),
            Some(cli),
        ));
    }
}

pub fn emit_class_and_life_samples(
    data: &GameData,
    life: &LifeSkillsToml,
    recipes: &LifeRecipesToml,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    for c in &data.classes.classes {
        let cid = format!("{:?}", c.id).to_lowercase();
        for sk in &c.skills {
            let cli = format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"auth\",\"select-sect\",\"--class\",\"{}\"]}}", cid);
            out.push(make_sample(
                format!("sft:class:{cid}:skill:{}", sk.id),
                fp,
                "ch1_sect",
                "ch1_02_select_sect",
                format!("门派技能真值 · {}({})", c.name, c.role_label),
                format!("{}技能「{}」的蓝耗、倍率与出手规则是什么？", c.name, sk.name),
                format!("若释放「{}」后是否需要休息回合，或需前置天赋？", sk.name),
                format!(
                    "读取 classes.toml：mp_cost={}，power_pct={:.0}%，hits={}，speed_factor={:.2}，rest_after_use={}，required_talent={:?}。",
                    sk.mp_cost, sk.power_pct, sk.hits, sk.speed_factor, sk.rest_after_use, sk.required_talent
                ),
                format!("耗蓝{}，倍率{:.0}%x{}段，休整={}", sk.mp_cost, sk.power_pct, sk.hits, sk.rest_after_use),
                Some(cli),
            ));
        }
        for tl in &c.talents {
            let cli = format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"talent\",\"allocate\",\"--talent\",\"{}\",\"--rank\",\"1\"]}}", tl.id);
            out.push(make_sample(
                format!("sft:class:{cid}:talent:{}", tl.id),
                fp,
                "ch1_sect",
                "ch1_03_allocate_talent",
                format!("门派天赋真值 · {}流派「{}」", c.name, tl.branch),
                format!("{}天赋「{}」的上限等级与互斥关系是什么？", c.name, tl.name),
                format!("如果同时尝试点选互斥天赋 {:?}，系统会允许吗？", tl.exclusive_with),
                format!("读取 classes.toml：max_rank={}，branch={}，exclusive_with={:?}。", tl.max_rank, tl.branch, tl.exclusive_with),
                format!("最高{}级；互斥={:?}", tl.max_rank, tl.exclusive_with),
                Some(cli),
            ));
        }
    }
    for br in &life.vigor.battle_rules {
        out.push(make_sample(
            format!("sft:life:vigor_battle:{}", br.battle_kind),
            fp,
            "ch2_life",
            "ch2_02_vigor_economy",
            format!("XianLife 精力经济真值 · 离线回复={}", life.vigor.offline_regen_per_hour),
            format!("参与「{}」战斗胜负分别如何影响精力？离线挂机能回精力吗？", br.battle_kind),
            "如果改为离线等待 10 小时，精力会增加多少？如果该战斗战败会扣多少精力？".into(),
            format!(
                "读取 life_skills.toml：offline_regen_per_hour={}，{} 胜利+{}、战败-{}，精力上限{}。",
                life.vigor.offline_regen_per_hour, br.battle_kind, br.win_gain, br.loss_penalty, life.vigor.max
            ),
            format!("胜利+{}精力，战败-{}精力，离线回复为0", br.win_gain, br.loss_penalty),
            Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"life\",\"status\"]}".into()),
        ));
    }
    for r in &recipes.recipes {
        let cli = format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"life\",\"craft\",\"--recipe\",\"{}\"]}}", r.id);
        out.push(make_sample(
            format!("sft:life:recipe:{}", r.id),
            fp,
            "ch2_life",
            "ch2_03_first_craft",
            format!("生活技能配方 · 职业={}", r.profession),
            format!("制作「{}」需要消耗多少精力与银两？支持双倍产出吗？", r.name),
            format!("若精力低于 {} 或当前职业不是 {}，能否制作「{}」？", r.vigor_cost, r.profession, r.name),
            format!(
                "读取 life_skill_recipes.toml：profession={}，vigor_cost={}，silver_cost={}，allow_double_yield={}。",
                r.profession, r.vigor_cost, r.silver_cost, r.allow_double_yield
            ),
            format!("消耗{}精力与{}银两，双倍产出={}", r.vigor_cost, r.silver_cost, r.allow_double_yield),
            Some(cli),
        ));
    }
}

pub fn emit_equip_gem_enlighten_samples(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    let grades = [
        (Grade::Wu, "戊", data.equipment.grade_affix_counts.wu),
        (Grade::Ding, "丁", data.equipment.grade_affix_counts.ding),
        (Grade::Bing, "丙", data.equipment.grade_affix_counts.bing),
        (Grade::Yi, "乙", data.equipment.grade_affix_counts.yi),
        (Grade::Jia, "甲", data.equipment.grade_affix_counts.jia),
    ];
    for slot in &data.equipment.slots {
        for (g, g_zh, affixes) in grades {
            out.push(make_sample(
                format!("sft:equip:slot:{:?}:{:?}", slot.slot, g).to_lowercase(),
                fp,
                "ch3_equip",
                "ch3_01_craft_and_identify",
                "无等级装备与天干五品体系".into(),
                format!("{}品「{}」的主副属性与随机词条数量是多少？", g_zh, slot.name),
                format!("如果玩家等级仅为 1 级，能否直接穿戴甲品「{}」？", slot.name),
                format!(
                    "读取 equipment.toml：no_equip_level={}，{}品词条数={}，主属性{:?}，副属性{:?}。",
                    data.equipment.no_equip_level, g_zh, affixes, slot.primary_stat, slot.secondary_stat
                ),
                format!("主{:?}/副{:?}，{}条词条，无等级限制", slot.primary_stat, slot.secondary_stat, affixes),
                Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"inventory\",\"list\"]}".into()),
            ));
        }
    }
    for app in &data.equipment_appearances.appearances {
        let reqs = app
            .required_materials
            .iter()
            .map(|m| format!("{}x{}", m.material_id, m.count))
            .collect::<Vec<_>>()
            .join("+");
        out.push(make_sample(
            format!("sft:equip:appearance:{}", app.id),
            fp,
            "ch3_equip",
            "ch3_01_craft_and_identify",
            format!("装备外观锻造真值 · 部位={:?}", app.slot),
            format!("锻造外观「{}」({})需要哪些灵材与锻造银两？", app.name, app.style_tag),
            "若少准备 1 个灵材能否成功锻造白坯？".into(),
            format!(
                "读取 equipment_appearances.toml 与 equipment.toml：灵材={}，锻造费={}银两，鉴定费={}银两。",
                reqs, data.equipment.craft_rules.craft_cost_silver, data.equipment.craft_rules.identify_cost_silver
            ),
            format!("灵材[{}]，锻造{}银/鉴定{}银", reqs, data.equipment.craft_rules.craft_cost_silver, data.equipment.craft_rules.identify_cost_silver),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"equip\",\"craft\",\"--appearance\",\"{}\"]}}", app.id)),
        ));
    }
    let gcfg = &data.gems;
    for gem in &gcfg.gems {
        for lv in 1..=gcfg.max_potential_level {
            let val = gem.value_per_level * u32::from(lv);
            let pot = gcfg
                .potential_bonus_pct_by_level
                .iter()
                .find(|p| p.gem_level == lv)
                .map(|p| p.extra_main_stat_pct)
                .unwrap_or(0.0);
            let is_pot = lv > gcfg.max_safe_level;
            out.push(make_sample(
                format!("sft:gem:{}:lv{:02}", gem.id, lv),
                fp,
                "ch3_equip",
                "ch3_04_gem_synth_and_socket",
                format!("宝石合成与太虚定灵玉规则 · 安全上限={}级", gcfg.max_safe_level),
                format!("{}级「{}」提供多少属性？帮战后是否面临潜能跌落风险？", lv, gem.name),
                format!("若将{}级「{}」投入跨服帮战且未绑定{}，战后会发生什么？", lv, gem.name, gcfg.spirit_anchor_jade.name),
                format!(
                    "读取 gems.toml：基础值={}*{}=+{} {:?}；is_potential={}，额外主属性+{:.0}%；{}级以上需{}防跌落。",
                    gem.value_per_level, lv, val, gem.stat, is_pot, pot, gcfg.max_safe_level + 1, gcfg.spirit_anchor_jade.name
                ),
                if is_pot {
                    format!("+{val} {:?} 且触发潜能+{pot:.0}%，需{}保级", gem.stat, gcfg.spirit_anchor_jade.name)
                } else {
                    format!("+{val} {:?}，安全档永不跌落", gem.stat)
                },
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"gem\",\"socket\",\"--kind\",\"{:?}\",\"--level\",\"{}\"]}}", gem.kind, lv)),
            ));
        }
    }
    for sch in &data.enlightenment.schools {
        for r in &sch.resonances {
            out.push(make_sample(
                format!("sft:enlighten:{}:{}pc", sch.id, r.pieces),
                fp,
                "ch3_equip",
                "ch3_05_enlightenment_and_burn",
                format!("悟道流派共鸣真值 · {}", sch.name),
                format!("{}集齐{}件套共鸣提供何种加成？装备燃魂后跨服帮战怎么续燃？", sch.name, r.pieces),
                format!(
                    "若燃魂装备(+{:.0}%)打完跨服帮战后不用{}续燃会怎样？",
                    data.equipment.burn_rules.burn_stat_bonus_pct,
                    data.equipment.burn_rules.renewal_elixir_name
                ),
                format!(
                    "读取 enlightenment.toml 与 equipment.toml：{} {}件套 {:?}+{}；燃魂+{:.0}%，withers_after_world_guild_war={}，续燃物={}。",
                    sch.name, r.pieces, r.stat, r.bonus_value,
                    data.equipment.burn_rules.burn_stat_bonus_pct,
                    data.equipment.burn_rules.withers_after_world_guild_war,
                    data.equipment.burn_rules.renewal_elixir_name
                ),
                format!("{:?}+{}；燃魂+{:.0}%需{}续燃", r.stat, r.bonus_value, data.equipment.burn_rules.burn_stat_bonus_pct, data.equipment.burn_rules.renewal_elixir_name),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"enlightenment\",\"bind\",\"--school\",\"{}\"]}}", sch.id)),
            ));
        }
    }
}
