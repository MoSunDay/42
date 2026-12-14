//! High-value cross-system counterfactual & multi-hop routing SFT emitters grounded 100%
//! in `GameData` TOML tables (capture tools, affix ranges, gem-slot legality, artifact multi-cast,
//! crafting material / artifact / gem source routing, and pet active skill profiles).

use game_data::{GameData, Grade};

use crate::telemetry::compiler::make_sample;
use crate::telemetry::rule_kb_export::GuideReasoningSample;

pub fn emit_cross_system_counterfactuals(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    emit_capture_tool_grid(data, fp, out);
    emit_affix_and_gem_slot_matrix(data, fp, out);
    emit_artifact_multicast_and_routing(data, fp, out);
    emit_pet_active_skills_and_material_routing(data, fp, out);
    emit_pet_grade_and_class_formation_synergies(data, fp, out);
}

fn emit_capture_tool_grid(data: &GameData, fp: &str, out: &mut Vec<GuideReasoningSample>) {
    let cr = &data.pet_realm.capture_rules;
    let grades = [
        (Grade::Wu, "wu", "戊", cr.grade_mod_wu_bps),
        (Grade::Ding, "ding", "丁", cr.grade_mod_ding_bps),
        (Grade::Bing, "bing", "丙", cr.grade_mod_bing_bps),
        (Grade::Yi, "yi", "乙", cr.grade_mod_yi_bps),
        (Grade::Jia, "jia", "甲", cr.grade_mod_jia_bps),
    ];
    for tool in &cr.tools {
        for hp_pct in [100u8, 50, 20, 10] {
            let missing = (100 - hp_pct.max(cr.low_hp_floor_pct)) as i32;
            let span = (100 - cr.low_hp_floor_pct).max(1) as i32;
            let low_hp = (i32::from(cr.max_low_hp_bonus_bps) * missing) / span;
            for (g, gk, gz, gmod) in grades {
                let is_bing_plus = matches!(g, Grade::Bing | Grade::Yi | Grade::Jia);
                let tool_b = i32::from(tool.bonus_bps)
                    + if is_bing_plus { i32::from(tool.bing_plus_bonus_bps) } else { 0 };
                let raw = i32::from(cr.base_rate_full_hp_bps) + low_hp + gmod + tool_b;
                let rate = raw.clamp(i32::from(cr.min_rate_bps), i32::from(cr.max_rate_bps));
                out.push(make_sample(
                    format!("sft:cf:cap_tool:{}:hp{hp_pct}:{gk}", tool.item_def_id),
                    fp,
                    "ch4_pets",
                    "ch4_01_pet_realm_capture",
                    format!("万兽仙境捉宠道具加成真值 · {}", tool.item_def_id),
                    format!("使用「{}」捕捉{}%血量的{}品野宠，最终成功率是多少？", tool.item_def_id, hp_pct, gz),
                    format!("若不带「{}」裸抓该目标，成功率会降低多少基点？", tool.item_def_id),
                    format!(
                        "读取 pet_realm.toml：道具基础+{}bps，丙+额外+{}bps(适用={})，合计={}bps => clamp=[{},{}]={:.2}%。",
                        tool.bonus_bps, tool.bing_plus_bonus_bps, is_bing_plus, rate,
                        cr.min_rate_bps, cr.max_rate_bps, f32::from(rate as u16) / 100.0
                    ),
                    format!("{:.2}% ({}bps)，道具净贡献+{}bps", f32::from(rate as u16) / 100.0, rate, tool_b),
                    Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"capture\",\"--tool\",\"{}\"]}}", tool.item_def_id)),
                ));
            }
        }
    }
}

fn emit_affix_and_gem_slot_matrix(data: &GameData, fp: &str, out: &mut Vec<GuideReasoningSample>) {
    for affix in &data.equipment.affix_pool {
        let tiers = [
            ("ding", "丁", &affix.ranges.ding),
            ("bing", "丙", &affix.ranges.bing),
            ("yi", "乙", &affix.ranges.yi),
            ("jia", "甲", &affix.ranges.jia),
        ];
        for (gk, gz, rng) in tiers {
            out.push(make_sample(
                format!("sft:cf:affix:{}:{gk}", affix.id),
                fp,
                "ch3_equip",
                "ch3_01_craft_and_identify",
                format!("装备随机词条区间真值 · {:?}({:?})", affix.name, affix.stat),
                format!("{}品装备鉴定出词条「{}」({:?})的数值区间是多少？", gz, affix.name, affix.stat),
                "若为戊品白装，会携带随机词条吗？".into(),
                format!(
                    "读取 equipment.toml：{}品「{}」区间={}..{}；戊品词条数={}（无随机词条）。",
                    gz, affix.name, rng.min, rng.max, data.equipment.grade_affix_counts.wu
                ),
                format!("{}..{} ({:?})，戊品0条词条", rng.min, rng.max, affix.stat),
                Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"equip\",\"identify\"]}".into()),
            ));
        }
    }
    for gem in &data.gems.gems {
        for slot_spec in &data.equipment.slots {
            let slot = slot_spec.slot;
            let allowed = gem.allowed_slots.contains(&slot);
            out.push(make_sample(
                format!("sft:cf:gem_slot:{}:{:?}", gem.id, slot).to_lowercase(),
                fp,
                "ch3_equip",
                "ch3_04_gem_synth_and_socket",
                format!("宝石部位限制真值 · {}", gem.name),
                format!("能否将「{}」({:?})镶嵌到 {:?} 装备部位？", gem.name, gem.stat, slot),
                "如果强行向非允许部位镶嵌，服务端会怎么处理？该宝石允许哪些部位？".into(),
                format!(
                    "读取 gems.toml：{} allowed_slots={:?}，当前部位 {:?} 合法={}；不合法会被服务端拒绝。",
                    gem.name, gem.allowed_slots, slot, allowed
                ),
                if allowed {
                    format!("允许镶嵌于 {:?}，每级+{}{:?}", slot, gem.value_per_level, gem.stat)
                } else {
                    format!("禁止镶嵌于 {:?}，仅允许 {:?}", slot, gem.allowed_slots)
                },
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"gem\",\"socket\",\"--kind\",\"{:?}\",\"--slot\",\"{:?}\"]}}", gem.kind, slot)),
            ));
        }
    }
}

fn emit_artifact_multicast_and_routing(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    let ac = &data.artifacts;
    for art in &ac.artifacts {
        for casts in [2u16, 4u16, 6u16] {
            let pve_loss = casts * ac.pve_charge_cost_per_cast;
            let pvp_loss = casts * ac.pvp_charge_cost_per_cast;
            let rem_pvp = ac.max_charges.saturating_sub(pvp_loss);
            out.push(make_sample(
                format!("sft:cf:artifact_casts:{}:x{casts}", art.id),
                fp,
                "ch5_artifacts",
                "ch5_02_artifact_recharge_quiz",
                format!("法器多次施放充能推演 · {}", art.name),
                format!("满层({}层)「{}」连续在跨服帮战 PVP 施放 {} 次后剩余几层？换成 PVE 呢？", ac.max_charges, art.name, casts),
                format!("如果原本只剩 {} 层，还能在 PVP 连续施放 {} 次吗？", casts.saturating_sub(1), casts),
                format!(
                    "读取 artifacts.toml：PVP每次-{}共扣{}剩余{}层；PVE每次-{}共扣{}保持{}层。",
                    ac.pvp_charge_cost_per_cast, pvp_loss, rem_pvp, ac.pve_charge_cost_per_cast, pve_loss, ac.max_charges
                ),
                format!("PVP剩{}层，PVE不扣保持{}层", rem_pvp, ac.max_charges),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"artifact\",\"cast\",\"--id\",\"{}\"]}}", art.id)),
            ));
        }
        out.push(make_sample(
            format!("sft:cf:artifact_source:{}", art.id),
            fp,
            "ch5_artifacts",
            "ch5_01_equip_artifact_dock",
            format!("法器产出路由真值 · {}", art.name),
            format!("法器「{}」({:?})可通过哪些大世界地图与日常活动获取？", art.name, art.category),
            "如果只刷安全区主城不进产出图或活动，能稳定刷到该法器吗？".into(),
            format!(
                "读取 artifacts.toml：source_maps={:?}，source_activities={:?}，品级范围 {:?}..{:?}。",
                art.source_maps, art.source_activities, art.min_grade, art.max_grade
            ),
            format!("产出图{:?}，产出活动{:?}", art.source_maps, art.source_activities),
            Some(format!(
                "{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"map\",\"travel\",\"--map\",\"{}\"]}}",
                art.source_maps.first().map(String::as_str).unwrap_or("M01")
            )),
        ));
    }
}

fn emit_pet_active_skills_and_material_routing(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    for pet in &data.pets.archetypes {
        for sk in &pet.active_skills {
            out.push(make_sample(
                format!("sft:cf:pet_active:{}:{}", pet.id, sk.id),
                fp,
                "ch4_pets",
                "ch4_04_pet_loadout_summon",
                format!("宠物主动技能真值 · {}({:?})", pet.name, pet.role),
                format!("宠物「{}」的主动技能「{}」耗蓝、冷却、倍率与目标范围是多少？", pet.name, sk.name),
                format!("若当前宠物剩余法力不足 {}，该回合能否施放「{}」？", sk.mp_cost, sk.name),
                format!(
                    "读取 pets.toml：kind={:?}，target={:?}，mp_cost={}，cd={}，power={:.0}%x{}，ignore_def={:.0}%。",
                    sk.kind, sk.target, sk.mp_cost, sk.cooldown_turns, sk.power_pct, sk.hits, sk.ignore_def_pct
                ),
                format!("耗蓝{}，CD {}回合，倍率{:.0}%x{}，目标{:?}", sk.mp_cost, sk.cooldown_turns, sk.power_pct, sk.hits, sk.target),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"summon\",\"--pet\",\"{}\"]}}", pet.id)),
            ));
        }
        out.push(make_sample(
            format!("sft:cf:pet_source:{}", pet.id),
            fp,
            "ch4_pets",
            "ch4_01_pet_realm_capture",
            format!("宠物获取路径真值 · {}", pet.name),
            format!("宠物「{}」可在哪些地图或活动中遭遇与获取？骨架系别是什么？", pet.name),
            "在主城安全区散步能遇暗雷抓到该宠物吗？".into(),
            format!(
                "读取 pets.toml：source_maps={:?}，source_activities={:?}，skeleton_family={}。",
                pet.source_maps, pet.source_activities, pet.skeleton_family
            ),
            format!("产出图{:?}，活动{:?}，骨架={}", pet.source_maps, pet.source_activities, pet.skeleton_family),
            Some("{\"tool\":\"xianmeng-cli\",\"cmd\":[\"map\",\"travel\",\"--map\",\"L01\"]}".into()),
        ));
    }
    for mat in &data.equipment.crafting_materials {
        out.push(make_sample(
            format!("sft:cf:craft_mat_source:{}", mat.id),
            fp,
            "ch3_equip",
            "ch3_01_craft_and_identify",
            format!("装备锻造灵材产出路由 · {}", mat.name),
            format!("锻造灵材「{}」({})在哪些地图和活动中掉落？", mat.name, mat.id),
            "若缺少该灵材，应先传送哪张产出图或开启哪项日常？".into(),
            format!(
                "读取 equipment.toml：source_maps={:?}，source_activities={:?}，说明：{}。",
                mat.source_maps, mat.source_activities, mat.description
            ),
            format!("地图{:?}，活动{:?}", mat.source_maps, mat.source_activities),
            Some(format!(
                "{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"map\",\"travel\",\"--map\",\"{}\"]}}",
                mat.source_maps.first().map(String::as_str).unwrap_or("M01")
            )),
        ));
    }
}

fn emit_pet_grade_and_class_formation_synergies(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    for pet in &data.pets.archetypes {
        let tiers = [
            ("ding", "丁", &pet.aptitude_ranges.ding),
            ("bing", "丙", &pet.aptitude_ranges.bing),
            ("yi", "乙", &pet.aptitude_ranges.yi),
            ("jia", "甲", &pet.aptitude_ranges.jia),
        ];
        for (gk, gz, rng) in tiers {
            out.push(make_sample(
                format!("sft:cf:pet_apt:{}:{gk}", pet.id),
                fp,
                "ch4_pets",
                "ch4_02_pet_wash_aptitude",
                format!("宠物洗髓品级资质区间 · {}({:?})", pet.name, pet.role),
                format!("{}品「{}」洗髓后的核心资质区间与成长系数是多少？", gz, pet.name),
                format!("若洗出{}品资质 {}，是否已接近该品级上限？洗髓会改变宠物等级吗？", gz, rng.max),
                format!(
                    "读取 pets.toml：{}品资质区间={}..{}，物攻系数={:.2}、法攻系数={:.2}、速度系数={:.2}；无等级体系下洗髓直接重随机资质。",
                    gz, rng.min, rng.max, pet.role_multipliers.patk, pet.role_multipliers.matk, pet.role_multipliers.spd
                ),
                format!("{}品资质 {}..{}，速系{:.2}/攻系{:.2}/{:.2}", gz, rng.min, rng.max, pet.role_multipliers.spd, pet.role_multipliers.patk, pet.role_multipliers.matk),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"pet\",\"wash\",\"--pet\",\"{}\"]}}", pet.id)),
            ));
        }
    }
    for cls in &data.classes.classes {
        let cid = format!("{:?}", cls.id).to_lowercase();
        for eff in &data.party_formation.effects {
            out.push(make_sample(
                format!("sft:cf:class_formation:{cid}:{:?}", eff.id).to_lowercase(),
                fp,
                "ch6_formation",
                "ch6_02_formation_tradeoff_quiz",
                format!("门派×阵法双向制衡组合推演 · {} × {}", cls.name, eff.name),
                format!("{}({})选用「{}」阵法效果时，攻防速血变化与战术代价是什么？", cls.name, cls.role_label, eff.name),
                "若该角色出战了一只高速隐攻宠，阵法的速度与承伤修正会同步给宠物吗？".into(),
                format!(
                    "读取 classes.toml 与 party_formation.toml：{}基础速度权重={:.2}，阵效「{}」伤害{:+}%/承伤{:+}%/速度{:+}%/血量{:+}%，applies_to_pets={}。",
                    cls.name, cls.stat_weights.spd, eff.name,
                    eff.dmg_dealt_pct, eff.dmg_taken_pct, eff.spd_pct, eff.hp_pct,
                    data.party_formation.applies_to_pets
                ),
                format!(
                    "攻{:+}%/受{:+}%/速{:+}%/血{:+}%，宠物不吃阵效",
                    eff.dmg_dealt_pct, eff.dmg_taken_pct, eff.spd_pct, eff.hp_pct
                ),
                Some(format!("{{\"tool\":\"xianmeng-cli\",\"cmd\":[\"party\",\"set-effect\",\"--effect\",\"{:?}\"]}}", eff.id)),
            ));
        }
    }
}
