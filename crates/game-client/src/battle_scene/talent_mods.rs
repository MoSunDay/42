//! Pure talent-rank to skill-card modifier calculator (`compute_skill_talent_modifiers`).

use std::collections::BTreeMap;

use game_data::{SkillKind, SkillSpec};

/// Compute effective skill parameters & human-readable active talent enhancement summaries
/// from the player's allocated 6-point school specialization ranks.
pub fn compute_skill_talent_modifiers(
    sk: &SkillSpec,
    talent_ranks: &BTreeMap<String, u8>,
) -> (u8, u16, u16, Vec<String>) {
    let rank = |id: &str| -> u8 { talent_ranks.get(id).copied().unwrap_or(0) };
    let mut eff_targets = sk.max_targets;
    let mut eff_power = sk.power_pct.round().max(0.0) as u16;
    let mut eff_ignore = sk.ignore_def_pct.round().max(0.0) as u16;
    let mut bonuses = Vec::new();

    match sk.id.as_str() {
        // ---- 灵虚宫 ----
        "lingxu_fengshen_seal" => {
            let r_art = rank("lx_seal_artifact");
            if r_art >= 1 {
                bonuses.push(if r_art >= 2 {
                    "禁器玄篆 Lv.2：追加封禁法器 · 封印命中 +5%".to_string()
                } else {
                    "禁器玄篆 Lv.1：额外封禁敌方法器".to_string()
                });
            }
            let r_med = rank("lx_seal_medicine");
            if r_med >= 1 {
                bonuses.push(if r_med >= 2 {
                    "断药玄篆 Lv.2：追加封禁吃药/受药 · 封印命中 +5%".to_string()
                } else {
                    "断药玄篆 Lv.1：额外封禁目标吃药/受药".to_string()
                });
            }
        }
        "lingxu_suomai_seal" | "lingxu_mishen_chaos" => {
            let r_art = rank("lx_seal_artifact");
            if r_art >= 2 {
                bonuses.push("禁器玄篆 Lv.2：全系封印兼封法器 · 命中 +5%".to_string());
            }
            let r_med = rank("lx_seal_medicine");
            if r_med >= 2 {
                bonuses.push("断药玄篆 Lv.2：全系封印兼封药品 · 命中 +5%".to_string());
            }
        }
        "lingxu_shigu_mark" => {
            let r = rank("lx_thunder_focus");
            if r > 0 {
                bonuses.push(format!("太乙诛邪 Lv.{r}：破防幅度额外 +{}%", r * 5));
            }
        }
        "lingxu_taiyi_thunder" => {
            let r = rank("lx_thunder_focus");
            if r > 0 {
                let pct = r as u16 * 12;
                eff_power = ((eff_power as f32) * (1.0 + pct as f32 / 100.0)).round() as u16;
                bonuses.push(format!("太乙诛邪 Lv.{r}：伤害 +{pct}%"));
            }
        }

        // ---- 天剑阁 ----
        "tianjian_triple_slash"
        | "tianjian_pierce_star"
        | "tianjian_cangfeng_strike"
        | "tianjian_antiheal_blade" => {
            let r_sf = rank("tj_single_focus");
            if r_sf > 0 {
                let dmg_pct = r_sf as u16 * 8;
                let ign = r_sf as u16 * 4;
                eff_power = ((eff_power as f32) * (1.0 + dmg_pct as f32 / 100.0)).round() as u16;
                eff_ignore = eff_ignore.saturating_add(ign);
                bonuses.push(format!("绝锋破军 Lv.{r_sf}：伤害 +{dmg_pct}% · 额外破甲 +{ign}%"));
            }
            let r_ex = rank("tj_execute_fury");
            if r_ex > 0 {
                bonuses.push(format!(
                    "孤剑摄魂 Lv.{r_ex}：残血(<45%)增伤 +{}% · 击倒回怒 +{}",
                    r_ex * 10,
                    r_ex * 10
                ));
            }
        }
        "tianjian_frost_blades" => {
            let r_aoe = rank("tj_aoe_focus");
            if r_aoe > 0 {
                let dmg_pct = r_aoe as u16 * 10;
                eff_power = ((eff_power as f32) * (1.0 + dmg_pct as f32 / 100.0)).round() as u16;
                if r_aoe >= 2 {
                    eff_targets = eff_targets.saturating_add(1);
                    bonuses.push(format!("万剑归霜 Lv.{r_aoe}：伤害 +{dmg_pct}% · 目标 4→{eff_targets}"));
                } else {
                    bonuses.push(format!("万剑归霜 Lv.{r_aoe}：伤害 +{dmg_pct}%"));
                }
            }
            let r_shred = rank("tj_aoe_shred");
            if r_shred > 0 {
                bonuses.push(format!("寒锋裂甲 Lv.{r_shred}：命中附加 2 回合物防 -{}%", r_shred * 8));
            }
        }
        "tianjian_counter_guard" => {
            let r = rank("tj_guard_mastery");
            if r > 0 {
                let extra = if r >= 2 { " · 额外 1 回合物免" } else { "" };
                bonuses.push(format!("剑心不动 Lv.{r}：反震伤害 +{}%{extra}", r * 25));
            }
        }

        // ---- 玄雷殿 ----
        "xuanlei_sky_thunder" | "xuanlei_mana_drain_bolt" | "xuanlei_karma_flame" => {
            let r_aoe = rank("xl_aoe_focus");
            if r_aoe > 0 {
                let dmg_pct = r_aoe as u16 * 9;
                eff_power = ((eff_power as f32) * (1.0 + dmg_pct as f32 / 100.0)).round() as u16;
                if sk.id == "xuanlei_karma_flame" && r_aoe >= 2 {
                    eff_targets = eff_targets.saturating_add(1);
                    bonuses.push(format!("雷海滔天 Lv.{r_aoe}：群伤 +{dmg_pct}% · 目标 3→{eff_targets}"));
                } else {
                    bonuses.push(format!("雷海滔天 Lv.{r_aoe}：群体法伤 +{dmg_pct}%"));
                }
            }
            if sk.id == "xuanlei_mana_drain_bolt" {
                let r_mb = rank("xl_mana_burn");
                if r_mb > 0 {
                    bonuses.push(format!("震魂噬灵 Lv.{r_mb}：削蓝与削战意 +{}%", r_mb * 25));
                }
            }
            let r_cb = rank("xl_combo_surge");
            if r_cb > 0 {
                bonuses.push(format!(
                    "双雷交感 Lv.{r_cb}：法连率 +{}%（法连系数 {}%）",
                    r_cb * 6,
                    50 + r_cb * 10
                ));
            }
        }
        "xuanlei_chiyang_lotus" | "xuanlei_shield_breaker" => {
            let r = rank("xl_single_burst");
            if r > 0 {
                let dmg_pct = r as u16 * 10;
                eff_power = ((eff_power as f32) * (1.0 + dmg_pct as f32 / 100.0)).round() as u16;
                let burn_note = if sk.id == "xuanlei_chiyang_lotus" {
                    format!(" · 灼烧 +{}%", r * 20)
                } else {
                    String::new()
                };
                bonuses.push(format!("业莲焚心 Lv.{r}：伤害 +{dmg_pct}%{burn_note}"));
            }
        }
        "xuanlei_spirit_focus" => {
            let r = rank("xl_magic_ward");
            if r > 0 {
                bonuses.push(format!(
                    "玄雷护身 Lv.{r}：蓄力回合获得 {}% 法术免伤",
                    if r >= 2 { 100 } else { 50 }
                ));
            }
        }

        // ---- 济世谷 ----
        "jishi_spring_rain" | "jishi_lotus_cleanse" => {
            let r = rank("js_group_heal");
            if r > 0 {
                let h_pct = r as u16 * 12;
                eff_power = ((eff_power as f32) * (1.0 + h_pct as f32 / 100.0)).round() as u16;
                if sk.id == "jishi_spring_rain" && r >= 2 {
                    eff_targets = eff_targets.saturating_add(1);
                    bonuses.push(format!("甘霖普降 Lv.{r}：群疗 +{h_pct}% · 目标 4→{eff_targets}"));
                } else {
                    bonuses.push(format!("甘霖普降 Lv.{r}：群疗 +{h_pct}%"));
                }
            }
        }
        "jishi_shield_heal" | "jishi_revive_dew" => {
            let r = rank("js_single_heal");
            if r > 0 {
                let h_pct = r as u16 * 12;
                eff_power = ((eff_power as f32) * (1.0 + h_pct as f32 / 100.0)).round() as u16;
                let sh = if sk.id == "jishi_shield_heal" {
                    format!(" · 护盾 +{}%", r * 10)
                } else {
                    String::new()
                };
                bonuses.push(format!("灵枢单疗 Lv.{r}：疗愈 +{h_pct}%{sh}"));
            }
        }
        "jishi_phys_ward" => {
            let r = rank("js_phys_immune_ward");
            if r >= 2 {
                eff_targets = 2;
                bonuses.push("磐岳御兵诀 Lv.2：物理免疫护体目标 1→2".to_string());
            } else if r == 1 {
                bonuses.push("磐岳御兵诀 Lv.1：专精解锁 · 1 回合物理免疫".to_string());
            }
        }
        "jishi_lotus_wrath" => {
            let r = rank("js_magic_aoe_wrath");
            if r > 0 {
                let dmg_pct = r as u16 * 15;
                eff_power = ((eff_power as f32) * (1.0 + dmg_pct as f32 / 100.0)).round() as u16;
                if r >= 2 {
                    eff_targets = eff_targets.saturating_add(1);
                    bonuses.push(format!("青莲焚世诀 Lv.{r}：伤害 +{dmg_pct}% · 目标 3→{eff_targets}"));
                } else {
                    bonuses.push(format!("青莲焚世诀 Lv.{r}：专精解锁 · 伤害 +{dmg_pct}%"));
                }
            }
        }
        _ => {}
    }

    // Lingxu speed mastery applies to all Seal skills
    if sk.kind == SkillKind::Seal {
        let r_spd = rank("lx_speed_mastery");
        if r_spd > 0 {
            bonuses.push(format!(
                "御风先机 Lv.{r_spd}：基础速度 +{}% · 封印命中 +{}%",
                r_spd * 3,
                r_spd * 2
            ));
        }
    }

    (eff_targets, eff_power, eff_ignore, bonuses)
}

