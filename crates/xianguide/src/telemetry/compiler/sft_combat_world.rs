//! SFT sample emitters for Pets/Skills/L01 Capture Grid, Artifacts/Recharge/PVE-vs-PVP,
//! Medicines/Same-turn Resistance Ladder, Party Formation, Daily Activities, and World Maps.

use game_data::GameData;

use crate::telemetry::compiler::make_sample;
use crate::telemetry::rule_kb_export::GuideReasoningSample;

pub fn emit_pet_and_capture_samples(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    let rf = &data.pets.rating_formula;
    out.push(make_sample(
        "sft:pet:aptitude_vs_geared_human".into(),
        fp,
        "ch4_pets",
        "ch4_02_pet_wash_aptitude",
        format!(
            "召唤兽高天资定位 · 天资{}..{} vs 人物固定基础天资{}",
            rf.aptitude_min, rf.aptitude_max, data.classes.character_base_aptitude
        ),
        "召唤兽无法穿戴装备、宝石与点化，为什么它的天资上限远高于人物固定基础天资 100？完全体灵兽综合属性处于人物的什么比例？".into(),
        "若人物穿齐甲品装备+高级宝石+6件点化共鸣，完全体甲品满天资灵兽能否反超成型人物？".into(),
        format!(
            "读取 pets.toml 与 classes.toml：人物基础天资={}但拥有6部位装备+宝石+点化加成；灵兽无装备因此天资区间为 {}..{}，完全体综合属性约在成型人物 0.70 左右，严格低于硬上限 {:.0}%。",
            data.classes.character_base_aptitude,
            rf.aptitude_min,
            rf.aptitude_max,
            data.pets.max_ratio_vs_geared_human * 100.0
        ),
        format!(
            "天资 {}..{} 补偿无装备，完全体约人物 0.70 倍且不超 {:.0}% 上限",
            rf.aptitude_min,
            rf.aptitude_max,
            data.pets.max_ratio_vs_geared_human * 100.0
        ),
        Some(r#"{"tool":"xianmeng-cli","cmd":["pet","list"]}"#.into()),
    ));
    for pet in &data.pets.archetypes {
        out.push(make_sample(
            format!("sft:pet:arch:{}:profile", pet.id),
            fp,
            "ch4_pets",
            "ch4_01_pet_realm_capture",
            format!("宠物图鉴真值 · 出战池{} / 单场召唤上限{}", data.pets.max_loadout_slots, data.pets.max_battle_summons),
            format!("宠物「{}」的定位、天生特殊技与甲品资质区间是多少？", pet.name),
            format!("单场战斗中若已召唤{}只宠物，能否再召唤第{}只「{}」？", data.pets.max_battle_summons, data.pets.max_battle_summons + 1, pet.name),
            format!(
                "读取 pets.toml：role={:?}，innate_special={:?}，jia_aptitude={}..{}，max_battle_summons={}。",
                pet.role, pet.innate_special_skill, pet.aptitude_ranges.jia.min, pet.aptitude_ranges.jia.max, data.pets.max_battle_summons
            ),
            format!("{:?}，甲品资质{}..{}，单场上限{}只不可超额召唤", pet.role, pet.aptitude_ranges.jia.min, pet.aptitude_ranges.jia.max, data.pets.max_battle_summons),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"loadout\",\"--add\",\"{}\"]}}", pet.id)),
        ));
    }
    for fam in &data.pet_skills.general_families {
        for (tier_key, tier) in [("low", &fam.low), ("high", &fam.high)] {
            out.push(make_sample(
                format!("sft:pet:skill:{}:{}", fam.family_id, tier_key),
                fp,
                "ch4_pets",
                "ch4_03_pet_book_and_fuse",
                format!("宠物通用技能书 · 类别={:?} / 触发={:?}", fam.category, fam.trigger),
                format!("宠物技能书「{}」({})的数值倍率、触发率与语义标签是什么？", tier.name, tier.id),
                format!("若同时持有低级「{}」与高级「{}」，同家族升级规则为何？", fam.low.name, fam.high.name),
                format!(
                    "读取 pet_skills_general.toml：id={}，primary_pct={:.1}%，chance_pct={:.1}%，同家族高级({:.1}%)覆盖低级({:.1}%)。",
                    tier.id, tier.primary_pct, tier.chance_pct, fam.high.primary_pct, fam.low.primary_pct
                ),
                format!("主效{:.1}%/触发{:.1}%，同家族高阶覆盖低阶", tier.primary_pct, tier.chance_pct),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"learn-book\",\"--skill\",\"{}\"]}}", tier.id)),
            ));
        }
    }
    for sp in &data.pet_skills.special_skills {
        out.push(make_sample(
            format!("sft:pet:special:{}", sp.id),
            fp,
            "ch4_pets",
            "ch4_03_pet_book_and_fuse",
            format!("宠物特殊技真值 · 宠物最多{}特殊技", data.pet_skills.max_special_skills_per_pet),
            format!("特殊技「{}」的原生宠与核心数值是什么？", sp.name),
            format!("炼妖合宠时，非原生宠能否通过继承获得「{}」？", sp.name),
            format!(
                "读取 pet_skills_special.toml：native={:?}，primary_pct={:.1}%，chance_pct={:.1}%，可通过炼妖概率继承（上限{}）。",
                sp.native_archetypes, sp.primary_pct, sp.chance_pct, data.pet_skills.max_special_skills_per_pet
            ),
            format!("原生{:?}，主效{:.1}%，合宠可继承", sp.native_archetypes, sp.primary_pct),
            Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"fuse\"]}".into()),
        ));
    }
    let cr = &data.pet_realm.capture_rules;
    let grade_mods = [
        ("wu", "戊", cr.grade_mod_wu_bps),
        ("ding", "丁", cr.grade_mod_ding_bps),
        ("bing", "丙", cr.grade_mod_bing_bps),
        ("yi", "乙", cr.grade_mod_yi_bps),
        ("jia", "甲", cr.grade_mod_jia_bps),
    ];
    for hp_pct in [100u8, 70, 40, 20, 10] {
        let missing = (100 - hp_pct.max(cr.low_hp_floor_pct)) as i32;
        let span = (100 - cr.low_hp_floor_pct).max(1) as i32;
        let low_hp_bonus = (i32::from(cr.max_low_hp_bonus_bps) * missing) / span;
        for (gk, gz, gmod) in grade_mods {
            for ctrl in [false, true] {
                let ctrl_b = if ctrl { i32::from(cr.control_status_bonus_bps) } else { 0 };
                let raw = i32::from(cr.base_rate_full_hp_bps) + low_hp_bonus + ctrl_b + gmod;
                let clamped = raw.clamp(i32::from(cr.min_rate_bps), i32::from(cr.max_rate_bps));
                out.push(make_sample(
                    format!("sft:pet_realm:cap:hp{hp_pct}:{gk}:ctrl{}", u8::from(ctrl)),
                    fp,
                    "ch4_pets",
                    "ch4_01_pet_realm_capture",
                    format!("万兽仙境({})抓捕概率曲线真值", data.pet_realm.map_id),
                    format!("在 L01 遭遇{}品野宠，血量{}%、控场={}，裸抓成功率是多少？", gz, hp_pct, ctrl),
                    format!("若反事实切换控场状态为 {}，成功率会如何变化？整点丙+宠抓捕后需要胜利吗？", !ctrl),
                    format!(
                        "读取 pet_realm.toml：base={} + low_hp={} + ctrl={} + grade={} => clamp({}, {}) = {}bps ({:.2}%)；整点须胜={}。",
                        cr.base_rate_full_hp_bps, low_hp_bonus, ctrl_b, gmod,
                        cr.min_rate_bps, cr.max_rate_bps, clamped, f32::from(clamped as u16) / 100.0,
                        data.pet_realm.hourly_spawn.require_victory_for_capture
                    ),
                    format!("{:.2}% ({}bps)，整点丙+宠须战后胜利归属", f32::from(clamped as u16) / 100.0, clamped),
                    Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"capture\",\"--slot\",\"0\"]}".into()),
                ));
            }
        }
    }
}

pub fn emit_artifact_and_medicine_samples(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    out.push(make_sample(
        "sft:combat:revive_anti_heal_3t_70pct".into(),
        fp,
        "ch5_artifacts",
        "ch5_03_med_and_artifact_drill",
        "倒地拉起自带重伤 3 回合 · 重伤降低 70% 医疗效果".into(),
        "队友死亡倒地被复活技能、还魂丹或复活法器拉起后会附加什么状态？此时直接喂大血药或群疗会怎样？".into(),
        "若刚拉起的队友带有重伤，是先直接喂赤芝续脉膏好，还是先净化异常/套护盾再治疗好？".into(),
        "依据战斗核心规则：任意方式拉起倒地单位均自动附加 3 回合重伤(anti_heal)，重伤使技能治疗、法器回血、回血丹药及带重伤尸体二次拉起血量统一降低 70%(仅生效 30%)；护盾不受重伤削弱，因此应优先清异常或护盾保命后再抬血。".into(),
        "拉起自带 3 回合重伤，所有医疗效果降低 70%，宜先净重伤或加护盾再回血".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["battle","state"]}"#.into()),
    ));
    out.push(make_sample(
        "sft:combat:revive_anti_heal_non_stacking_reset".into(),
        fp,
        "ch5_artifacts",
        "ch5_03_med_and_artifact_drill",
        "重伤不叠加但可重置规则".into(),
        "处于重伤状态(剩余 1 回合)的单位若再次倒地被拉起，重伤会叠成 -140% 或 4 回合吗？".into(),
        "若重伤剩余 1 回合时被复活，二次拉起血量与重伤持续回合分别如何结算？".into(),
        "依据重伤不叠加可重置规则：重伤仅保留单一状态，医疗削弱恒定 70% 绝不叠加；带重伤倒地被二次拉起时复活血量同样降低 70%，随后重伤持续回合重置为 3 回合。".into(),
        "重伤不叠加(恒定-70%医疗)，二次拉起复活血量-70%且重伤回合重置为 3 回合".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["battle","state"]}"#.into()),
    ));
    let ac = &data.artifacts;
    let recharges = [
        ("wu", "戊", ac.recharge_by_grade.wu),
        ("ding", "丁", ac.recharge_by_grade.ding),
        ("bing", "丙", ac.recharge_by_grade.bing),
        ("yi", "乙", ac.recharge_by_grade.yi),
        ("jia", "甲", ac.recharge_by_grade.jia),
    ];
    for art in &ac.artifacts {
        out.push(make_sample(
            format!("sft:artifact:{}:pve_vs_pvp", art.id),
            fp,
            "ch5_artifacts",
            "ch5_01_equip_artifact_dock",
            format!("法器10槽与PVE/PVP充能真值 · 满层={}", ac.max_charges),
            format!("法器「{}」({:?})消耗多少怒气？在 PVE 与 PVP 施放分别扣几点充能？", art.name, art.category),
            format!("如果从 PVE 演武切换到跨服帮战 PVP 施放「{}」，充能消耗怎么变？", art.name),
            format!(
                "读取 artifacts.toml：rage_cost={}，pve_cost={}，pvp_cost={}，power={:.0}%，dur={}。",
                art.rage_cost, ac.pve_charge_cost_per_cast, ac.pvp_charge_cost_per_cast, art.power_pct, art.duration_turns
            ),
            format!("耗怒{}，PVE扣{}充能，PVP扣{}充能", art.rage_cost, ac.pve_charge_cost_per_cast, ac.pvp_charge_cost_per_cast),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"artifact\",\"equip\",\"--id\",\"{}\"]}}", art.id)),
        ));
        for (gk, gz, gain) in recharges {
            out.push(make_sample(
                format!("sft:artifact:{}:recharge:{gk}", art.id),
                fp,
                "ch5_artifacts",
                "ch5_02_artifact_recharge_quiz",
                format!("法器同类吞噬充能真值 · 槽位上限={}", ac.max_charges),
                format!("用1件{}品同类法器给6层「{}」充能，充能增加几点、封顶后为多少？", gz, art.name),
                "若原本已有8层再吞噬甲品(+8)，会超出满层上限吗？".into(),
                format!(
                    "读取 artifacts.toml：{}品充能+{}，min(6+{}, {})={}；封顶不超过{}。",
                    gz, gain, gain, ac.max_charges, (6 + gain).min(ac.max_charges), ac.max_charges
                ),
                format!("+{}层，6层起充至{}层（上限{}）", gain, (6 + gain).min(ac.max_charges), ac.max_charges),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"artifact\",\"recharge\",\"--target\",\"{}\"]}}", art.id)),
            ));
        }
    }
    let mc = &data.medicines;
    for med in &mc.medicines {
        for (idx, &red_pct) in mc.same_turn_reduction_pct.iter().enumerate() {
            let nth = idx + 1;
            let eff = (u64::from(med.base_value) * u64::from(100 - red_pct)) / 100;
            out.push(make_sample(
                format!("sft:medicine:{}:turn_use_{nth}", med.id),
                fp,
                "ch5_artifacts",
                "ch5_03_med_and_artifact_drill",
                format!("药品同回合抗药性真值 · 单场上限={}", mc.max_per_battle),
                format!("同回合第{}次对同一目标使用「{}」(基础值{})，抗药衰减与实际生效值是多少？", nth, med.name, med.base_value),
                format!("如果错开到下一回合使用「{}」，抗药衰减会重置为 0% 吗？", med.name),
                format!(
                    "读取 medicines.toml：第{}次衰减{}%，实际值={}*(100-{})%={}，can_revive={}；跨回合重置。",
                    nth, red_pct, med.base_value, red_pct, eff, med.can_revive
                ),
                format!("衰减{}%，生效值{}（次合重置）", red_pct, eff),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"medicine\",\"use\",\"--id\",\"{}\"]}}", med.id)),
            ));
        }
    }
}

pub fn emit_formation_daily_map_samples(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    let pf = &data.party_formation;
    for eff in &pf.effects {
        out.push(make_sample(
            format!("sft:formation:effect:{:?}", eff.id).to_lowercase(),
            fp,
            "ch6_formation",
            "ch6_01_party_and_formation",
            format!("5x3阵法双向制衡真值 · applies_to_pets={}", pf.applies_to_pets),
            format!("阵法效果「{}」的增益与代价分别是什么？对出战宠物生效吗？", eff.name),
            "若队伍中 5 名角色全选该阵法效果且带着高速宠，宠物的速度会受该阵效影响吗？".into(),
            format!(
                "读取 party_formation.toml：伤害{:+}%、承伤{:+}%、速度{:+}%、生命{:+}%；applies_to_pets={}，仅作用于人物角色。",
                eff.dmg_dealt_pct, eff.dmg_taken_pct, eff.spd_pct, eff.hp_pct, pf.applies_to_pets
            ),
            format!("攻{:+}%/受{:+}%/速{:+}%/血{:+}%，对宠物不生效", eff.dmg_dealt_pct, eff.dmg_taken_pct, eff.spd_pct, eff.hp_pct),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"party\",\"set-effect\",\"--effect\",\"{:?}\"]}}", eff.id)),
        ));
    }
    for pr in &pf.presets {
        out.push(make_sample(
            format!("sft:formation:preset:{}", pr.id),
            fp,
            "ch6_formation",
            "ch6_01_party_and_formation",
            format!("经典 5x3 阵型预设 · 最大{}人组队", pf.max_party_size),
            format!("预设阵型「{}」({})包含几个标准站位？", pr.name, pr.id),
            "单人开荒能否先创建 1 人队伍并套用该预设阵型？".into(),
            format!("读取 party_formation.toml：positions.len()={}，单人可建队配置预设并在战斗中生效。", pr.positions.len()),
            format!("含{}个标准坐标，单人即可建队套用", pr.positions.len()),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"party\",\"apply-preset\",\"--preset\",\"{}\"]}}", pr.id)),
        ));
    }
    for act in &data.activities.activities {
        out.push(make_sample(
            format!("sft:daily:activity:{}", act.id),
            fp,
            "ch7_daily_pvp",
            "ch7_01_nine_heavens_tower",
            "七大日常活动配额与PVP限制真值".into(),
            format!("日常「{}」的每日次数、可囤积上限、失败扣次与人数要求是多少？", act.name),
            format!("若挑战「{}」失败，会消耗当日次数吗？只能在 PVP 地图开启吗？", act.name),
            format!(
                "读取 activities.toml：daily={}，bank={}，failure_consumes_quota={}，party={}..{}，pvp_maps_only={}。",
                act.daily_limit, act.max_banked_charges, act.failure_consumes_quota, act.min_party_size, act.max_party_size, act.pvp_maps_only
            ),
            format!(
                "每日{}次(囤积{})，失败扣次={}，{}..{}人，仅PVP图={}",
                act.daily_limit, act.max_banked_charges, act.failure_consumes_quota, act.min_party_size, act.max_party_size, act.pvp_maps_only
            ),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"activity\",\"enter\",\"--id\",\"{}\"]}}", act.id)),
        ));
    }
    for m in &data.maps.maps {
        out.push(make_sample(
            format!("sft:world:map:{}", m.id),
            fp,
            "ch7_daily_pvp",
            "ch7_03_world_pvp_territory",
            "大世界10图安全区/PVP领土真值".into(),
            format!("地图「{}」({})是否为 PVP 地图及可争夺领土？", m.name, m.id),
            "在此地图挂机/采集是否会遭遇敌对玩家劫杀？帮派能否占领此地图？".into(),
            format!("读取 maps.toml：id={}，is_pvp={}，conquerable={}，is_main_city={}。", m.id, m.is_pvp, m.conquerable, m.is_main_city),
            format!("PVP={}，可占领={}", m.is_pvp, m.conquerable),
            Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"map\",\"travel\",\"--map\",\"{}\"]}}", m.id)),
        ));
    }
}
