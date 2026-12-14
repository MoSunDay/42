//! Startup redline & anti-monopoly invariant validators for `LifeSkillSpec`.

use std::collections::HashSet;

use game_data::{GameData, ItemDomainRef};

use crate::error::LifeError;
use crate::ports::{
    required_profession_for_action, total_grade_weight_bps, BattleKind, LifeActionKind,
};
use crate::spec::{equip_base_weights, LifeSkillSpec};
use crate::{BPS_SCALE, MAX_RANK_BONUS_BPS_CAP, MIN_RANKED_BONUS_BPS_FLOOR};

const ALL_BATTLE_KINDS: [BattleKind; 12] = [
    BattleKind::GuildWar,
    BattleKind::SpiritConvoyPvp,
    BattleKind::PvpWild,
    BattleKind::HexagramTrials,
    BattleKind::StarMansions,
    BattleKind::FivePeaksPurge,
    BattleKind::TaixuLabyrinth,
    BattleKind::NineHeavensTower,
    BattleKind::DaoSparring,
    BattleKind::InteractivePve,
    BattleKind::PetRealmAmbush,
    BattleKind::PetRealmHourlyBoss,
];

fn fail(msg: impl Into<String>) -> LifeError {
    LifeError::SpecInvariant(msg.into())
}

/// Enforce all startup invariants: vigor bounds, anti-win-trade ladders, talisman anti-arbitrage,
/// single-profession lock, anti-monopoly rank bonus curve, four-track caps, and `GameData` refs.
pub fn validate_spec(spec: &LifeSkillSpec, data: &GameData) -> Result<(), LifeError> {
    validate_vigor(spec, data)?;
    validate_profession(spec)?;
    validate_ranking_anti_monopoly(spec)?;
    validate_craft_guardrails(spec, data)?;
    validate_recipes(spec, data)?;
    Ok(())
}

fn validate_vigor(spec: &LifeSkillSpec, data: &GameData) -> Result<(), LifeError> {
    let v = &spec.vigor;
    if v.min != 0 {
        return Err(fail("vigor.min 必须为 0"));
    }
    if v.max < 500 || v.starter > v.max {
        return Err(fail("vigor.max 须 >= 500 且 starter <= max"));
    }
    if v.offline_regen_per_hour != 0 {
        return Err(fail("严禁离线自然恢复精力（offline_regen_per_hour 必须为 0）"));
    }
    if v.pvp_quick_retreat_floor_gain == 0 {
        return Err(fail("pvp_quick_retreat_floor_gain 必须 >= 1（保证胜必加精力）"));
    }

    let t = &v.talisman;
    if t.item_def_id.trim().is_empty() {
        return Err(fail("vigor.talisman.item_def_id 不可为空"));
    }
    if t.restore_vigor == 0 || t.craft_vigor_cost <= t.restore_vigor {
        return Err(fail(
            "凝精灵符必须存在转化损耗（craft_vigor_cost > restore_vigor > 0）以防零成本套利",
        ));
    }
    if t.daily_use_limit == 0 || t.daily_use_limit > 10 {
        return Err(fail("凝精灵符每日使用上限必须落在 1..=10 之间以防买符垄断"));
    }
    if t.grants_life_score {
        return Err(fail("凝精灵符严禁产出生活技能积分（防银两倒腾刷榜）"));
    }
    let Some(talisman_def) = data.items.get(&t.item_def_id) else {
        return Err(fail(format!("凝精灵符 '{}' 未注册在 XianItem 主字典中", t.item_def_id)));
    };
    match talisman_def.domain_ref {
        ItemDomainRef::VigorTalisman { restore_vigor } if restore_vigor == t.restore_vigor => {}
        _ => return Err(fail("凝精灵符字典 domain_ref 与 life_skills.toml restore_vigor 不一致")),
    }
    if talisman_def.fixed_grade.map(|g| !g.is_tradable()).unwrap_or(true) {
        return Err(fail("凝精灵符必须为丙品及以上可自由交易道具（支持丢商会卖）"));
    }

    let mut seen = HashSet::new();
    for rule in &v.battle_rules {
        if !seen.insert(rule.battle_kind) {
            return Err(fail(format!("重复配置 BattleKind: {:?}", rule.battle_kind)));
        }
        if rule.win_gain == 0 || rule.loss_penalty == 0 {
            return Err(fail(format!(
                "{:?} 必须满足 win_gain > 0 且 loss_penalty > 0",
                rule.battle_kind
            )));
        }
        if rule.loss_penalty > rule.win_gain {
            return Err(fail(format!(
                "{:?} 战败惩罚不可高于获胜收益",
                rule.battle_kind
            )));
        }
    }
    for required in ALL_BATTLE_KINDS {
        if !seen.contains(&required) {
            return Err(fail(format!("缺少战场精力规则配置: {:?}", required)));
        }
    }

    validate_decay_ladder(
        &v.pvp_same_opponent_decay
            .iter()
            .map(|s| (s.max_wins_inclusive, s.scale_bps, s.floor_gain))
            .collect::<Vec<_>>(),
        "pvp_same_opponent_decay",
    )?;
    validate_decay_ladder(
        &v.daily_gain_soft_caps
            .iter()
            .map(|s| (s.max_daily_gained_exclusive, s.scale_bps, s.floor_gain))
            .collect::<Vec<_>>(),
        "daily_gain_soft_caps",
    )?;
    Ok(())
}

fn validate_decay_ladder(steps: &[(u32, u32, u32)], name: &str) -> Result<(), LifeError> {
    if steps.is_empty() {
        return Err(fail(format!("{name} 阶梯表不可为空")));
    }
    let mut prev_bound = 0u32;
    let mut prev_scale = BPS_SCALE + 1;
    for &(bound, scale_bps, floor_gain) in steps {
        if bound <= prev_bound {
            return Err(fail(format!("{name} 阈值必须严格递增")));
        }
        if scale_bps > BPS_SCALE || scale_bps > prev_scale {
            return Err(fail(format!("{name} 缩放系数必须 <= 10000 且单调递减")));
        }
        if floor_gain == 0 {
            return Err(fail(format!("{name} 保底增益必须 >= 1（保证胜必加精力）")));
        }
        prev_bound = bound;
        prev_scale = scale_bps;
    }
    Ok(())
}

fn validate_profession(spec: &LifeSkillSpec) -> Result<(), LifeError> {
    let p = &spec.profession;
    if p.max_active_professions != 1 {
        return Err(fail("每人仅可学习 1 种生活技能（max_active_professions 必须为 1）"));
    }
    if p.respec_cooldown_days < 7 {
        return Err(fail("转修冷静期不得低于 7 天（1 个完整帮战周期）"));
    }
    if p.respec_silver_cost < 50_000 {
        return Err(fail("转修银两门槛不得低于 50,000 银两"));
    }
    if !p.clear_season_score_on_respec {
        return Err(fail("转修时必须清零旧专精当季积分以防跨系刷榜套利"));
    }
    Ok(())
}

fn validate_ranking_anti_monopoly(spec: &LifeSkillSpec) -> Result<(), LifeError> {
    let r = &spec.ranking;
    if r.cycle_days != 7 {
        return Err(fail("排行积分统计周期必须固定为 7 天（cycle_days == 7）"));
    }
    if r.epoch_rollover_retain_bps != 0 {
        return Err(fail("排行积分每 7 天必须彻底清零（epoch_rollover_retain_bps == 0），总积分永久保留"));
    }
    if r.hard_cap_bps > MAX_RANK_BONUS_BPS_CAP {
        return Err(fail(format!(
            "排行加成硬顶 {} bps 超过架构反垄断上限 {} bps",
            r.hard_cap_bps, MAX_RANK_BONUS_BPS_CAP
        )));
    }
    if r.min_top1_bps < 1_200 || r.min_top1_bps > r.hard_cap_bps {
        return Err(fail("min_top1_bps 必须落在 1200..=hard_cap_bps 之间以保证冲榜吸引力"));
    }
    if r.unranked_scored_bonus_bps < MIN_RANKED_BONUS_BPS_FLOOR {
        return Err(fail("入榜有分保底加成不得低于 400 bps（+4.0%）"));
    }
    if r.rookie_ramp_max_bps >= r.unranked_scored_bonus_bps {
        return Err(fail("新人爬坡加成上限必须严格小于入榜有分保底加成"));
    }
    if r.tiers.is_empty() {
        return Err(fail("ranking.tiers 不可为空"));
    }

    let mut expected_min_rank = 1u32;
    let mut prev_bonus = u32::MAX;
    let mut top1_bps: Option<u32> = None;
    let mut top10_bps: Option<u32> = None;

    for tier in &r.tiers {
        if tier.min_rank != expected_min_rank || tier.max_rank < tier.min_rank {
            return Err(fail(format!(
                "ranking.tiers 区间不连续或非法: {}..={}",
                tier.min_rank, tier.max_rank
            )));
        }
        if tier.bonus_bps > r.hard_cap_bps {
            return Err(fail(format!(
                "档位 {}..={} 加成 {} bps 超出反垄断硬顶 {}",
                tier.min_rank, tier.max_rank, tier.bonus_bps, r.hard_cap_bps
            )));
        }
        if tier.bonus_bps < r.unranked_scored_bonus_bps {
            return Err(fail("榜单档位加成不可低于入榜保底加成"));
        }
        if tier.bonus_bps > prev_bonus {
            return Err(fail("榜单加成必须随名次严格单调非递增"));
        }
        if tier.min_rank == 1 {
            top1_bps = Some(tier.bonus_bps);
        }
        if tier.min_rank <= 10 && tier.max_rank >= 10 {
            top10_bps = Some(tier.bonus_bps);
        }
        prev_bonus = tier.bonus_bps;
        expected_min_rank = tier.max_rank + 1;
    }

    let top1 = top1_bps.ok_or_else(|| fail("ranking.tiers 必须包含第 1 名"))?;
    let top10 = top10_bps.ok_or_else(|| fail("ranking.tiers 必须覆盖第 10 名"))?;
    if top1 < r.min_top1_bps {
        return Err(fail(format!(
            "榜首加成 {} bps 过低（低于吸引力下限 {} bps）",
            top1, r.min_top1_bps
        )));
    }
    if top1.saturating_sub(top10) > r.max_top1_to_top10_gap_bps {
        return Err(fail(format!(
            "榜首与第 10 名加成落差 {} bps 过大（上限 {} bps），易引发头部垄断",
            top1 - top10,
            r.max_top1_to_top10_gap_bps
        )));
    }
    Ok(())
}

fn validate_craft_guardrails(spec: &LifeSkillSpec, data: &GameData) -> Result<(), LifeError> {
    let ef = &spec.equip_forge;
    if total_grade_weight_bps(equip_base_weights(ef)) != BPS_SCALE {
        return Err(fail("equip_forge 基础五品权重之和必须等于 10000 bps"));
    }
    if ef.max_jia_weight_bps < ef.base_jia_bps || ef.max_jia_weight_bps > 300 {
        return Err(fail("equip_forge.max_jia_weight_bps 必须落在 base_jia..=300 bps"));
    }

    let al = &spec.alchemy;
    if al.combat_double_yield_hard_cap_bps > 2_500 {
        return Err(fail("炼丹双产硬顶不得超过 2500 bps（25%）以防丹药通胀"));
    }

    let ac = &spec.artifact_craft;
    if ac.base_initial_charges + ac.max_bonus_initial_charges > data.artifacts.max_charges {
        return Err(fail("炼器初始灵韵 + 榜位加赠不可超过法器 max_charges"));
    }

    let bt = &spec.beast_taming;
    if bt.min_protected_slot_weight_bps < 6_000 || bt.min_protected_slot_weight_bps > BPS_SCALE {
        return Err(fail("训兽打书护心技最低被顶权重必须 >= 6000 bps（严禁 100% 锁技）"));
    }
    if bt.fusion_special_hard_cap_bps > 3_500 {
        return Err(fail("训兽炼妖特技遗传硬顶不得超过 3500 bps（35%）"));
    }
    if bt.fusion_general_bonus_hard_cap_bps > 400 {
        return Err(fail("训兽炼妖一般技每档榜位增量不得超过 400 bps（+4%）"));
    }

    if spec.commission.market_tax_bps == 0 || spec.commission.default_expire_hours == 0 {
        return Err(fail("仙坊代工税率与超时小时数必须 > 0"));
    }
    Ok(())
}

fn validate_recipes(spec: &LifeSkillSpec, data: &GameData) -> Result<(), LifeError> {
    if spec.recipes.is_empty() {
        return Err(fail("recipes 不可为空"));
    }
    let mut ids = HashSet::new();
    for recipe in &spec.recipes {
        if recipe.id.trim().is_empty() || !ids.insert(recipe.id.as_str()) {
            return Err(fail(format!("重复或空的配方 ID: '{}'", recipe.id)));
        }
        if recipe.vigor_cost == 0 {
            return Err(fail(format!("配方 '{}' 精力消耗必须 > 0", recipe.id)));
        }
        if recipe.score_tier_bps == 0 {
            return Err(fail(format!("配方 '{}' 积分档位系数必须 > 0", recipe.id)));
        }
        let expected_prof = required_profession_for_action(recipe.action);
        if recipe.profession != expected_prof {
            return Err(fail(format!(
                "配方 '{}' 专精 {:?} 与动作 {:?} 所属专精 {:?} 冲突",
                recipe.id, recipe.profession, recipe.action, expected_prof
            )));
        }
        for req in &recipe.materials {
            if req.count == 0 {
                return Err(fail(format!("配方 '{}' 材料数量不可为 0", recipe.id)));
            }
            let exists = data.items.get(&req.item_id).is_some()
                || data.items.for_crafting_material(&req.item_id).is_some();
            if !exists {
                return Err(fail(format!(
                    "配方 '{}' 引用了未知材料 '{}'",
                    recipe.id, req.item_id
                )));
            }
        }
        if let Some(med_id) = &recipe.output_medicine_id {
            if data.medicine(med_id).is_none() {
                return Err(fail(format!(
                    "配方 '{}' 引用了未知丹药 '{}'",
                    recipe.id, med_id
                )));
            }
        }
        if let Some(art_id) = &recipe.output_artifact_id {
            if data.artifact(art_id).is_none() {
                return Err(fail(format!(
                    "配方 '{}' 引用了未知法器 '{}'",
                    recipe.id, art_id
                )));
            }
        }
        if let Some(item_id) = &recipe.output_item_id {
            if data.items.get(item_id).is_none() {
                return Err(fail(format!(
                    "配方 '{}' 引用了未知产出物品 '{}'",
                    recipe.id, item_id
                )));
            }
            if recipe.action == LifeActionKind::BrewMedicine && recipe.allow_double_yield {
                return Err(fail(format!(
                    "稀缺养成灵药配方 '{}' 严禁开启双倍暴击（allow_double_yield 必须为 false）",
                    recipe.id
                )));
            }
        }
    }
    Ok(())
}
