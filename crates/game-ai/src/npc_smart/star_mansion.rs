//! 二十八宿 (Star Mansions — Four Symbols Elite Squads) powered by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).

use game_core::battle::{BattleEngine, EncounterRule};
use game_core::{assemble_tiered_npc_unit, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, DeathExitPolicy, TalentAllocation, TurnCommand, UnitRef};
use xiantier::{aggressiveness_factor, resolve_tier_ai_preset};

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

/// Spawn a complete themed 5-unit 二十八宿 squad (`1 主怪 + 2 护法` StayCorpse triad + `2 随从` ExitOnDeath)
/// strictly dressed & pet-matched to `star` (`1★ 戊-` .. `7★ 甲+`).
pub fn build_star_mansion_squad_with_star(
    data: &GameData,
    formation: StarMansionFormation,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let specs = formation_roster(formation);
    let low_star_bps: u32 = match star.as_u8() {
        1 => 500,
        2 => 300,
        3 => 450,
        4 => 350,
        _ => 0,
    };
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
            let (role_tag, death_policy, linked_group, role_bps, display_name) = match slot {
                0 => (
                    "主怪",
                    DeathExitPolicy::StayCorpse,
                    Some("star_triad"),
                    11_000u32 + low_star_bps,
                    format!("{name}·主"),
                ),
                1 => (
                    "护法",
                    DeathExitPolicy::StayCorpse,
                    Some("star_triad"),
                    10_200u32 + low_star_bps,
                    format!("{name}·左护法"),
                ),
                2 => (
                    "护法",
                    DeathExitPolicy::StayCorpse,
                    Some("star_triad"),
                    10_200u32 + low_star_bps,
                    format!("{name}·右护法"),
                ),
                _ => (
                    "随从",
                    DeathExitPolicy::ExitOnDeath,
                    None,
                    9_500u32 + low_star_bps,
                    name.to_string(),
                ),
            };
            let unit_seed = seed ^ 0x2828_1901 ^ ((slot as u64 + 1).wrapping_mul(0xA24B_AED4));
            let mut unit = assemble_tiered_npc_unit(
                data,
                UnitRef { side, slot: slot as u8 },
                &display_name,
                cid,
                &allocs,
                arts,
                &[(20_000 + slot as u64, pet_id)],
                star,
                role_bps,
                unit_seed,
            )
            .expect("canonical Star Mansion unit must assemble cleanly")
            .with_death_policy(death_policy)
            .with_role_tag(role_tag);
            if let Some(grp) = linked_group {
                unit = unit.with_linked_group(grp);
            }
            super::strip_wraith_from_npc_pets(&mut unit);
            unit
        })
        .collect()
}

/// Build the full 二十八宿 (Star Mansion) encounter with its canonical Triad Simultaneous-Death rule
/// (`1 主怪 + 2 护法` mutual end-of-turn revive; all minions & summons exit on death).
pub fn build_star_mansion_encounter_with_star(
    data: &GameData,
    formation: StarMansionFormation,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, Vec<EncounterRule>, String) {
    let units = build_star_mansion_squad_with_star(data, formation, star, side, seed);
    let rules = vec![EncounterRule::StarMansionTriadRevive {
        side,
        boss_slot: 0,
        guardian_slots: [1, 2],
        revive_hp_pct: 50,
    }];
    let summary = format!(
        "【{}】三元同陨：主怪与2名护法须同回合同时死亡（回合末护法拉主/主拉死护法），其余随从与所有召唤兽死亡即退场",
        formation.title()
    );
    (units, rules, summary)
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
    let mut plan = TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, side, &cfg);
    let boss_ref = UnitRef { side, slot: 0 };
    let boss_low_hp = engine
        .unit(boss_ref)
        .is_some_and(|u| u.alive && !u.departed && u.hp.saturating_mul(100) <= u.stats.hp.max(1).saturating_mul(45));
    let mut guardian_protected_boss = false;

    for (actor, action) in &mut plan.decisions {
        // Triad revival happens automatically at end of round: redirect manual revives on triad slots
        let targets_triad_revive = match &action.command {
            TurnCommand::UseSkill { skill_id, target } if skill_id == "jishi_revive" => {
                target.side == side && target.slot <= 2
            }
            TurnCommand::UseMedicine { target, .. } => {
                target.side == side
                    && target.slot <= 2
                    && engine.unit(*target).is_some_and(|u| !u.alive)
            }
            _ => false,
        };
        let actor_unit = engine.unit(*actor);
        let actor_can_attack = actor_unit.is_some_and(|u| {
            u.alive
                && !game_core::battle::is_resting(&u.statuses)
                && !game_core::battle::is_sealed_all(&u.statuses)
        });
        let actor_has_perception = actor_unit.is_some_and(|u| u.has_perception());
        if targets_triad_revive {
            let valid_enemy = if actor_can_attack {
                engine
                    .alive_units_on_side(game_core::battle::opposite_side(side))
                    .into_iter()
                    .find(|&e| {
                        engine
                            .unit(e)
                            .is_some_and(|eu| eu.alive && (actor_has_perception || !eu.is_stealthed()))
                    })
            } else {
                None
            };
            if let Some(enemy) = valid_enemy {
                action.command = TurnCommand::BasicAttack { target: enemy };
                action.reason = "star_triad_auto_revive_save_turn";
            } else {
                action.command = TurnCommand::Defend;
            }
        }
        // When main boss is critical, one non-healer guardian shields/protects the boss
        if boss_low_hp
            && !guardian_protected_boss
            && !actor.slot.eq(&0)
            && (actor.slot == 1 || actor.slot == 2)
            && actor_unit.is_some_and(|u| {
                u.alive
                    && !game_core::battle::is_resting(&u.statuses)
                    && u.class_id != Some(ClassId::Jishi)
            })
        {
            action.command = TurnCommand::Protect { ally: boss_ref };
            action.reason = "star_guardian_protect_boss";
            guardian_protected_boss = true;
        }
    }
    plan
}
