//! 二十八宿 (Star Mansions — Four Symbols Elite Squads) powered by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).

use game_core::battle::BattleEngine;
use game_core::{assemble_tiered_npc_unit, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TalentAllocation, UnitRef};
use xiantier::{aggressiveness_factor, resolve_tier_ai_preset, BPS_SCALE};

use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::utility::{TeamDecisionPlanner, TeamTurnPlan};

/// 4 themed Star Mansion (二十八宿) tactical squad archetypes across the Four Symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StarMansionFormation {
    /// 青龙·角木双封阵 — Dual high-speed Lingxu sealers (artifact-lock + medicine-lock)
    AzureDragonControl,
    /// 白虎·奎木双锋阵 — Dual single-target Tianjian burst + 破军双锋剑
    WhiteTigerBurst,
    /// 朱雀·翼火三雷阵 — Triple Xuanlei magic AoE + mana/rage drain
    VermilionBirdMagic,
    /// 玄武·斗木铁壁阵 — Dual Jishi (phys-immune ward + group heal) + counter-guard Tianjian
    BlackTortoiseCounter,
}

impl StarMansionFormation {
    pub const fn title(self) -> &'static str {
        match self {
            Self::AzureDragonControl => "青龙·角木双封阵",
            Self::WhiteTigerBurst => "白虎·奎木双锋阵",
            Self::VermilionBirdMagic => "朱雀·翼火三雷阵",
            Self::BlackTortoiseCounter => "玄武·斗木铁壁阵",
        }
    }

    pub fn strategy_config(self) -> StrategyConfig {
        match self {
            Self::AzureDragonControl => StrategyConfig::from_profile(CombatProfile::Balanced)
                .with_focus_role(ClassId::Jishi)
                .with_aggressiveness(1.05),
            Self::WhiteTigerBurst => StrategyConfig::from_profile(CombatProfile::GuildWarAllIn)
                .with_focus_role(ClassId::Xuanlei)
                .with_aggressiveness(1.30),
            Self::VermilionBirdMagic => StrategyConfig::from_profile(CombatProfile::GuildWarAllIn)
                .with_aggressiveness(1.25),
            Self::BlackTortoiseCounter => StrategyConfig::from_profile(CombatProfile::Conservative)
                .with_aggressiveness(0.85),
        }
    }
}

#[allow(clippy::type_complexity)]
fn formation_roster(
    formation: StarMansionFormation,
) -> [(ClassId, &'static str, &'static [(&'static str, u8)], &'static [&'static str], &'static str); 5] {
    match formation {
        StarMansionFormation::AzureDragonControl => [
            (
                ClassId::Lingxu,
                "角木蛟·禁器封",
                &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant", "art_fuyao_flag", "art_xuanshuang_seal", "art_taiqing_vase", "art_liangyi_mirror", "art_xuanhuang_bell", "art_suxue_cup", "art_guixu_gourd"],
                "pet_yunling",
            ),
            (
                ClassId::Lingxu,
                "亢金龙·断药封",
                &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_xuanshuang_seal", "art_songfeng_fan", "art_chengfeng_seal", "art_hanyu_pendant", "art_taiqing_vase", "art_liangyi_mirror", "art_xuanhuang_bell", "art_suxue_cup", "art_guixu_gourd"],
                "pet_yunling",
            ),
            (
                ClassId::Tianjian,
                "氐土貉·孤锋剑",
                &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
                &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_chixiao_banner", "art_suohun_bell", "art_liangyi_mirror", "art_xuanhuang_bell", "art_suxue_cup", "art_taiqing_vase", "art_guixu_gourd"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Xuanlei,
                "房日兔·玄雷使",
                &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)],
                &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "心月狐·灵医",
                &[("js_group_heal", 3), ("js_phys_immune_ward", 2)],
                &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman", "art_xuanhuang_bell", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_hanyu_pendant", "art_guixu_gourd", "art_lihuo_lamp"],
                "pet_xuanjia_turtle",
            ),
        ],
        StarMansionFormation::WhiteTigerBurst => [
            (
                ClassId::Lingxu,
                "奎木狼·迅影封",
                &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant", "art_xuanshuang_seal", "art_liangyi_mirror", "art_taiqing_vase", "art_xuanhuang_bell", "art_suxue_cup", "art_pojun_sword", "art_guixu_gourd"],
                "pet_yunling",
            ),
            (
                ClassId::Tianjian,
                "娄金狗·绝锋剑",
                &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
                &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_chixiao_banner", "art_suohun_bell", "art_liangyi_mirror", "art_xuanhuang_bell", "art_suxue_cup", "art_taiqing_vase", "art_guixu_gourd"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Tianjian,
                "胃土雉·破军剑",
                &[("tj_single_focus", 3), ("tj_aoe_shred", 2)],
                &["art_pojun_sword", "art_chixiao_banner", "art_guanri_cone", "art_cangqiong_drum", "art_suohun_bell", "art_liangyi_mirror", "art_xuanhuang_bell", "art_suxue_cup", "art_taiqing_vase", "art_guixu_gourd"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Xuanlei,
                "昴日鸡·业莲法",
                &[("xl_single_burst", 3), ("xl_combo_surge", 2)],
                &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "毕月乌·救世医",
                &[("js_single_heal", 3), ("js_phys_immune_ward", 2)],
                &["art_taiqing_vase", "art_fanhun_talisman", "art_xuanhuang_bell", "art_ganlin_chalice", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_hanyu_pendant", "art_guixu_gourd", "art_lihuo_lamp"],
                "pet_moyu_golem",
            ),
        ],
        StarMansionFormation::VermilionBirdMagic => [
            (
                ClassId::Lingxu,
                "井木犴·控场封",
                &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_fuyao_flag", "art_chengfeng_seal", "art_hanyu_pendant", "art_liangyi_mirror", "art_taiqing_vase", "art_xuanhuang_bell", "art_suxue_cup", "art_lihuo_lamp", "art_guixu_gourd"],
                "pet_yunling",
            ),
            (
                ClassId::Xuanlei,
                "鬼金羊·九天法",
                &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)],
                &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Xuanlei,
                "柳土獐·噬灵法",
                &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)],
                &["art_lihuo_lamp", "art_suxue_cup", "art_liangyi_mirror", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Xuanlei,
                "星日马·焚天法",
                &[("xl_single_burst", 3), ("xl_magic_ward", 2)],
                &["art_lihuo_lamp", "art_suxue_cup", "art_liangyi_mirror", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "张月鹿·甘霖医",
                &[("js_group_heal", 3), ("js_magic_aoe_wrath", 2)],
                &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman", "art_xuanhuang_bell", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_hanyu_pendant", "art_guixu_gourd", "art_lihuo_lamp"],
                "pet_xuanjia_turtle",
            ),
        ],
        StarMansionFormation::BlackTortoiseCounter => [
            (
                ClassId::Lingxu,
                "斗木獬·守御封",
                &[("lx_seal_artifact", 2), ("lx_thunder_focus", 3)],
                &["art_suohun_bell", "art_jinglei_drum", "art_zhenyue_seal", "art_hanyu_pendant", "art_liangyi_mirror", "art_taiqing_vase", "art_xuanhuang_bell", "art_suxue_cup", "art_pojun_sword", "art_guixu_gourd"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Tianjian,
                "牛金牛·不动剑",
                &[("tj_guard_mastery", 2), ("tj_aoe_focus", 3)],
                &["art_xuanhuang_bell", "art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_suohun_bell", "art_liangyi_mirror", "art_suxue_cup", "art_taiqing_vase", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Xuanlei,
                "女土蝠·玄盾法",
                &[("xl_magic_ward", 2), ("xl_aoe_focus", 3)],
                &["art_liangyi_mirror", "art_lihuo_lamp", "art_suxue_cup", "art_suohun_bell", "art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_pojun_sword", "art_hanyu_pendant", "art_guixu_gourd"],
                "pet_xuanjia_turtle",
            ),
            (
                ClassId::Jishi,
                "虚日鼠·御兵医",
                &[("js_phys_immune_ward", 2), ("js_single_heal", 3)],
                &["art_xuanhuang_bell", "art_taiqing_vase", "art_fanhun_talisman", "art_ganlin_chalice", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_hanyu_pendant", "art_guixu_gourd", "art_lihuo_lamp"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Jishi,
                "危月燕·济世医",
                &[("js_group_heal", 3), ("js_single_heal", 3)],
                &["art_liangyi_mirror", "art_ganlin_chalice", "art_guixu_gourd", "art_taiqing_vase", "art_xuanhuang_bell", "art_suxue_cup", "art_suohun_bell", "art_hanyu_pendant", "art_fanhun_talisman", "art_lihuo_lamp"],
                "pet_xuanjia_turtle",
            ),
        ],
    }
}

/// Spawn a complete themed 5-hero + 5-pet 二十八宿 squad using its canonical default star (`4★ 丙`).
pub fn build_star_mansion_squad(
    data: &GameData,
    formation: StarMansionFormation,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    build_star_mansion_squad_with_star(data, formation, ChallengeStar::Star4Bing, side, seed)
}

/// Spawn a complete themed 5-hero + 5-pet 二十八宿 squad strictly dressed & pet-matched to `star` (`1★ 戊-` .. `7★ 甲+`).
pub fn build_star_mansion_squad_with_star(
    data: &GameData,
    formation: StarMansionFormation,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let specs = formation_roster(formation);
    specs
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, arts, pet_id))| {
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let unit_seed = seed ^ 0x2828_1901 ^ ((slot as u64 + 1).wrapping_mul(0xA24B_AED4));
            assemble_tiered_npc_unit(
                data,
                UnitRef { side, slot: slot as u8 },
                name,
                cid,
                &allocs,
                arts,
                &[(20_000 + slot as u64, pet_id)],
                star,
                BPS_SCALE,
                unit_seed,
            )
            .expect("canonical Star Mansion unit must assemble cleanly")
        })
        .collect()
}

/// Decide one turn for 二十八宿 using default `4★ 丙` intensity.
pub fn decide_star_mansion_turn(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    formation: StarMansionFormation,
) -> TeamTurnPlan {
    decide_star_mansion_turn_with_star(engine, data, side, formation, ChallengeStar::Star4Bing)
}

/// Decide one turn for 二十八宿 with aggressiveness scaled by `xiantier::resolve_tier_ai_preset`.
pub fn decide_star_mansion_turn_with_star(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    formation: StarMansionFormation,
    star: ChallengeStar,
) -> TeamTurnPlan {
    let mut cfg = formation.strategy_config();
    if let Ok(preset) = resolve_tier_ai_preset(data, star) {
        let factor = aggressiveness_factor(&preset);
        let scaled = (cfg.aggressiveness * factor).clamp(0.65, 1.50);
        cfg = cfg.with_aggressiveness(scaled);
    }
    TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, side, &cfg)
}
