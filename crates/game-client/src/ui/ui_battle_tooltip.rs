//! Pure-functional Guofeng hover tooltip models & renderers for in-battle spells (`法术/宠技`)
//! and all 24 canonical tactical artifacts (`法器`).

use game_data::{ArtifactCategory, ArtifactSpec, Grade, SkillKind};

use crate::battle_scene::{ArtifactButtonView, SkillButtonView};
use crate::ui::ui_theme::{
    grade_color, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Pure normalized display model for a hovered spell or pet active skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillTooltipModel {
    pub title: String,
    pub kind_label: &'static str,
    pub scope_label: &'static str,
    pub stats_line: String,
    pub status_line: Option<String>,
    pub description: String,
    pub talent_bonuses: Vec<String>,
    pub footer_note: String,
    pub is_error_footer: bool,
}

/// Pure normalized display model for a hovered tactical artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactTooltipModel {
    pub title: String,
    pub grade: Grade,
    pub category_label: &'static str,
    pub scope_label: &'static str,
    pub tactic_role: String,
    pub effect_desc: String,
    pub stats_line: String,
    pub charge_rule: String,
    pub footer_note: String,
    pub is_error_footer: bool,
}

pub const fn skill_kind_zh(kind: SkillKind) -> &'static str {
    match kind {
        SkillKind::PhysicalAttack => "物理",
        SkillKind::MagicAttack => "法术",
        SkillKind::Seal => "封印",
        SkillKind::Debuff => "减益",
        SkillKind::Heal => "治疗",
        SkillKind::Cleanse => "净化",
        SkillKind::Revive => "复活",
        SkillKind::Buff => "增益",
        SkillKind::CounterStance => "防反",
        SkillKind::ChargeUp => "蓄力",
    }
}

pub fn target_scope_zh(hint: &str) -> &'static str {
    if hint.contains("SelfOnly") { "自身" }
    else if hint.contains("EnemyAll") { "敌方全体" }
    else if hint.contains("EnemyMulti") { "敌方群体" }
    else if hint.contains("AllyDeadAll") { "己方倒地全体" }
    else if hint.contains("AllyDead") { "己方倒地单体" }
    else if hint.contains("AllyAll") { "己方全体" }
    else if hint.contains("AllyMulti") { "己方群体" }
    else if hint.contains("Ally") { "己方单体" }
    else { "敌方单体" }
}

pub const fn artifact_category_zh(cat: ArtifactCategory) -> &'static str {
    match cat {
        ArtifactCategory::MajorTactic => "大特技",
        ArtifactCategory::Offensive => "进攻点杀",
        ArtifactCategory::ControlCleanse => "控怒解控",
        ArtifactCategory::SpeedMod => "速度调控",
        ArtifactCategory::StatMod => "属性增益",
    }
}

pub fn status_effect_zh(key: &str) -> &'static str {
    match key {
        "seal_magic" => "封法",
        "seal_magic_and_shred" => "封法破防",
        "seal_both" => "双封",
        "seal_artifact" => "封器",
        "seal_medicine" => "封药",
        "chaos" => "混乱",
        "def_down_major" | "pdef_down" | "mdef_down" => "破防",
        "seal_immune" => "抗封护体",
        "bonus_vs_sealed" => "对受封目标增伤",
        "rest" => "用后调息休息",
        "delayed_strike" => "次合极速蓄势斩",
        "anti_heal" => "重伤（医疗-70%）",
        "counter_stance" => "防反架势",
        "burn" => "灼烧",
        "mana_burn" => "削蓝削怒",
        "shield_breaker" => "破盾增伤",
        "matk_crit_up" => "聚灵增暴",
        "shield" => "吸收护盾",
        "cleanse_all" => "全状态净化",
        "patk_pdef_up" => "物攻物防提升",
        "matk_mdef_up" => "法攻法防提升",
        "phys_immune" => "物理免疫",
        "magic_immune" => "法术免疫",
        "dazed" => "眩晕打断",
        "poison" => "持续中毒",
        "bleed" => "流血",
        "stealth" => "隐身",
        _ => "特殊状态",
    }
}

/// Pure canonical Chinese effect explanation for all 24 tactical artifacts.
pub fn describe_artifact_effect(spec: &ArtifactSpec) -> String {
    let p = spec.power_pct.round().max(0.0) as u32;
    let dur = spec.duration_turns;
    match spec.effect_key.as_str() {
        "cleanse_all_and_heal_pct" => format!("清除己方全体封印与异常减益，并恢复 {p}% 最大气血。"),
        "cleanse_all" => "清除己方全体所有封印与异常减益状态。".into(),
        "magic_dmg_reduce" => format!("令己方全体受到的法术伤害降低 {p}%，持续 {dur} 回合。"),
        "phys_dmg_reduce_and_shield" => format!("令己方全体受到的物理伤害降低 {p}%（持续 {dur} 回合），并附加 12% 最大气血护盾。"),
        "mass_revive_sacrifice" => format!("复活己方全体倒地人物并恢复 {p}% 气血（拉起自带 3 回合重伤，医疗-70%）；施法者气血降至 10% 且法力清零。"),
        "group_heal_pct" => format!("为己方全体存活单位恢复 {p}% 最大气血。"),
        "single_heal_pct" => format!("为己方单体存活目标恢复 {p}% 最大气血。"),
        "single_revive_pct" => format!("复活己方单体倒地人物并恢复 {p}% 最大气血。"),
        "double_phys_strike" => format!("对敌方单体发动 2 段物理连击，总倍率 {p}%。"),
        "armor_pierce_phys" => format!("对敌方单体发动高破防物理重击（倍率 {p}%，无视 45% 物防）。"),
        "double_magic_strike" => format!("对敌方单体发动 2 段法术连击（总倍率 {p}%，无视 10% 法防）。"),
        "lifesteal_chase_buff" => format!("赋予自身 {dur} 回合追击增益，物理攻击附带 {p}% 吸血追击效果。"),
        "drain_rage" => format!("极速先手削减敌方单体 {p} 点战意，压制对手大特技节奏。"),
        "single_cleanse_seal_immune" => format!("清除己方单体封印与异常减益，并附加 {dur} 回合抗封护体。"),
        "single_cleanse_and_heal_pct" => format!("清除己方单体封印与异常减益，并恢复 {p}% 最大气血。"),
        "enemy_all_patk_down" => format!("使敌方全体物理攻击降低 {p}%（常驻持续生效）。"),
        "ally_spd_up" => format!("使己方单体速度提升 {p}%（常驻持续生效）。"),
        "enemy_spd_down" => format!("使敌方单体速度降低 {p}%（常驻持续生效）。"),
        "ally_all_spd_up" => format!("使己方全体速度提升 {p}%（常驻持续生效）。"),
        "ally_patk_up" => format!("使己方单体物理攻击提升 {p}%（常驻持续生效）。"),
        "enemy_dmg_down" => format!("使敌方单体造成伤害降低 {p}%（常驻持续生效）。"),
        "ally_pdef_up" => format!("使己方单体物理防御提升 {p}%（常驻持续生效）。"),
        "enemy_pdef_down" => format!("使敌方单体物理防御降低 {p}%（常驻持续生效）。"),
        "ally_all_pdef_up" => format!("使己方全体物理防御提升 {p}%（常驻持续生效）。"),
        _ => format!("{}（系数 {}%）。", spec.tactic_role, p),
    }
}

pub fn build_skill_tooltip_model(sk: &SkillButtonView, actor_downed: bool) -> SkillTooltipModel {
    let mut parts = vec![format!("法力 {}", sk.mp_cost)];
    if sk.max_targets > 1 { parts.push(format!("{}目标", sk.max_targets)); }
    if sk.hits > 1 { parts.push(format!("{}连击", sk.hits)); }
    if sk.power_pct > 0 { parts.push(format!("倍率 {}%", sk.power_pct)); }
    if sk.ignore_def_pct > 0 { parts.push(format!("破防 {}%", sk.ignore_def_pct)); }
    if sk.speed_factor_pct != 100 { parts.push(format!("速率 {}%", sk.speed_factor_pct)); }
    if sk.rest_after_use { parts.push("用后休息1回合".into()); }

    let status_line = sk.status_effect.as_deref().map(|key| {
        let zh = status_effect_zh(key);
        if sk.status_turns > 0 { format!("附加效果：{zh}（持续 {} 回合）", sk.status_turns) }
        else { format!("附加效果：{zh}") }
    });

    let needs_target = crate::ui::ui_battle_target::target_kind_from_hint(&sk.target_hint).is_some();
    let (footer_note, is_error_footer) = if let Some(reason) = &sk.disabled_reason {
        (format!("不可施放：{reason}"), true)
    } else if actor_downed {
        ("倒地预选：若本回合被队友/灵兽拉起，轮到出手时将自动施放".into(), false)
    } else if needs_target {
        ("点击选中后指定目标释放".into(), false)
    } else {
        ("点击立即施放".into(), false)
    };

    SkillTooltipModel {
        title: sk.name.clone(),
        kind_label: skill_kind_zh(sk.kind),
        scope_label: target_scope_zh(&sk.target_hint),
        stats_line: parts.join(" · "),
        status_line,
        description: sk.description.clone(),
        talent_bonuses: sk.talent_bonuses.clone(),
        footer_note,
        is_error_footer,
    }
}

pub fn build_artifact_tooltip_model(
    art: &ArtifactButtonView,
    spec: Option<&ArtifactSpec>,
    actor_downed: bool,
) -> ArtifactTooltipModel {
    let (category_label, scope_label, tactic_role, effect_desc, speed_pct, target_hint) =
        if let Some(sp) = spec {
            let hint = format!("{:?}", sp.target);
            (
                artifact_category_zh(sp.category),
                target_scope_zh(&hint),
                sp.tactic_role.clone(),
                describe_artifact_effect(sp),
                (sp.speed_factor * 100.0).round().max(1.0) as u16,
                hint,
            )
        } else {
            ("战术法器", "敌方单体", "仙门战术法器".into(), "释放法器特效扭转战局。".into(), 105, "EnemySingle".into())
        };

    let stats_line = format!("战意 {} · 速率 {}% · 充能 {}/{}", art.rage_cost, speed_pct, art.charges, art.max_charges);
    let charge_rule = if art.is_pvp_cost { "PVP 模式：每次祭出消耗 1 点充能".into() } else { "PVE 模式：祭出免扣充能".into() };
    let needs_target = crate::ui::ui_battle_target::target_kind_from_hint(&target_hint).is_some();
    let (footer_note, is_error_footer) = if let Some(reason) = &art.disabled_reason {
        (format!("不可祭出：{reason}"), true)
    } else if actor_downed {
        ("倒地预选：若本回合被队友/灵兽拉起，轮到出手时将自动祭出".into(), false)
    } else if needs_target {
        ("点击选中后指定目标祭出".into(), false)
    } else {
        ("点击立即祭出".into(), false)
    };

    ArtifactTooltipModel {
        title: art.name.clone(),
        grade: art.grade,
        category_label,
        scope_label,
        tactic_role,
        effect_desc,
        stats_line,
        charge_rule,
        footer_note,
        is_error_footer,
    }
}

pub fn build_artifact_spec_tooltip_model(
    spec: &ArtifactSpec,
    grade: Grade,
    charges: u16,
    max_charges: u16,
) -> ArtifactTooltipModel {
    let hint = format!("{:?}", spec.target);
    let speed_pct = (spec.speed_factor * 100.0).round().max(1.0) as u16;
    ArtifactTooltipModel {
        title: spec.name.clone(),
        grade,
        category_label: artifact_category_zh(spec.category),
        scope_label: target_scope_zh(&hint),
        tactic_role: spec.tactic_role.clone(),
        effect_desc: describe_artifact_effect(spec),
        stats_line: format!("战意 {} · 速率 {}% · 充能 {}/{}", spec.rage_cost, speed_pct, charges, max_charges),
        charge_rule: "PVP 每次消耗 1 充能 · PVE 免扣充能".into(),
        footer_note: "可用背包同名法器充能补满".into(),
        is_error_footer: false,
    }
}

pub fn format_skill_plain_tooltip(sk: &SkillButtonView, actor_downed: bool) -> String {
    let m = build_skill_tooltip_model(sk, actor_downed);
    let mut lines = vec![format!("{} [{} · {}]", m.title, m.kind_label, m.scope_label), m.stats_line, m.description];
    if let Some(st) = m.status_line { lines.push(st); }
    for b in m.talent_bonuses { lines.push(format!("★ {b}")); }
    lines.push(m.footer_note);
    lines.join("\n")
}

pub fn format_artifact_plain_tooltip(
    art: &ArtifactButtonView,
    spec: Option<&ArtifactSpec>,
    actor_downed: bool,
) -> String {
    let m = build_artifact_tooltip_model(art, spec, actor_downed);
    format!(
        "{} [{} · {} · {}]\n定位：{}\n{}\n{}\n{}\n{}",
        m.title, m.grade.zh_title(), m.category_label, m.scope_label,
        m.tactic_role, m.effect_desc, m.stats_line, m.charge_rule, m.footer_note,
    )
}

/// Show a rich Guofeng hover tooltip immediately at cursor whenever `resp` is hovered
/// (works for both enabled and disabled cards without 0.5s still-mouse delay).
pub fn show_instant_widget_tooltip(
    resp: &egui::Response,
    width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    if resp.hovered() {
        egui::Tooltip::for_widget(resp)
            .at_pointer()
            .gap(12.0)
            .width(width)
            .show(add_contents);
    }
}

pub fn render_skill_hover_tooltip(ui: &mut egui::Ui, m: &SkillTooltipModel) {
    ui.set_max_width(292.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(&m.title).size(13.0).strong().color(GOLD_HI));
        ui.label(egui::RichText::new(format!("[{} · {}]", m.kind_label, m.scope_label)).size(10.5).color(JADE_HI));
    });
    ui.label(egui::RichText::new(&m.stats_line).size(10.5).color(TEXT_SECONDARY));
    ui.separator();
    ui.label(egui::RichText::new(&m.description).size(11.5).color(TEXT_PRIMARY));
    if let Some(st) = &m.status_line {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(st).size(10.5).color(EMBER_HI));
    }
    if !m.talent_bonuses.is_empty() {
        ui.add_space(3.0);
        ui.label(egui::RichText::new("专精强化：").size(10.5).strong().color(GOLD_HI));
        for b in &m.talent_bonuses {
            ui.label(egui::RichText::new(format!("• {b}")).size(10.0).color(SAFE_HI));
        }
    }
    ui.separator();
    let foot_col = if m.is_error_footer { PVP_HI } else { SAFE_HI };
    ui.label(egui::RichText::new(&m.footer_note).size(10.5).color(foot_col));
}

pub fn render_artifact_hover_tooltip(ui: &mut egui::Ui, m: &ArtifactTooltipModel) {
    ui.set_max_width(296.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(&m.title).size(13.0).strong().color(grade_color(m.grade)));
        ui.label(
            egui::RichText::new(format!("[{} · {} · {}]", m.grade.zh_title(), m.category_label, m.scope_label))
                .size(10.5)
                .color(GOLD_HI),
        );
    });
    ui.label(egui::RichText::new(format!("定位：{}", m.tactic_role)).size(11.0).strong().color(JADE_HI));
    ui.separator();
    ui.label(egui::RichText::new(&m.effect_desc).size(11.5).color(TEXT_PRIMARY));
    ui.add_space(2.0);
    ui.label(egui::RichText::new(&m.stats_line).size(10.5).color(TEXT_SECONDARY));
    ui.label(egui::RichText::new(&m.charge_rule).size(10.0).color(TEXT_SECONDARY));
    ui.separator();
    let foot_col = if m.is_error_footer { PVP_HI } else { SAFE_HI };
    ui.label(egui::RichText::new(&m.footer_note).size(10.5).color(foot_col));
}
