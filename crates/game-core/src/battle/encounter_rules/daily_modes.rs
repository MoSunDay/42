//! Pure encounter rule handlers for 太虚秘境, 九重问道塔, 灵舟护航 & 论道演武.

use shared_proto::{BattleEvent, BattleSide, UnitExitReason, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::status::apply_or_refresh_status;

/// 太虚秘境开局注入玩家在 12×12 迷雾探索中获得的祝福光环。
pub(super) fn run_taixu_start_of_turn(
    engine: &mut BattleEngine,
    player_side: BattleSide,
    blessings: &[String],
    events: &mut Vec<BattleEvent>,
) {
    if engine.encounter_state.taixu_blessings_applied || engine.turn() != 1 {
        return;
    }
    engine.encounter_state.taixu_blessings_applied = true;
    if blessings.is_empty() {
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "taixu_phantom_notice".into(),
            banner: "【太虚破幻】秘境真身携太虚幻影现世——斩杀真身可令全部幻影瞬间坍缩退场！".into(),
            affected_units: Vec::new(),
        });
        return;
    }

    let hero_refs: Vec<UnitRef> = engine
        .units
        .values()
        .filter(|u| u.unit_ref.side == player_side && u.alive && !u.departed && !u.is_pet)
        .map(|u| u.unit_ref)
        .collect();

    let mut labels = Vec::new();
    for b in blessings {
        match b.as_str() {
            "crit_plus_15" => {
                labels.push("破军会心(+15%暴击)");
                for &r in &hero_refs {
                    if let Some(u) = engine.units.get_mut(&unit_key(r)) {
                        apply_or_refresh_status(&mut u.statuses, "taixu_crit_up", 99, 15);
                    }
                }
            }
            "speed_plus_15" => {
                labels.push("御风步法(+15%速度)");
                for &r in &hero_refs {
                    if let Some(u) = engine.units.get_mut(&unit_key(r)) {
                        apply_or_refresh_status(&mut u.statuses, "taixu_spd_up", 99, 15);
                    }
                }
            }
            "full_start_rage" => {
                labels.push("战意澎湃(满战意)");
                for &r in &hero_refs {
                    if let Some(u) = engine.units.get_mut(&unit_key(r)) {
                        let need = (u.max_rage as i16).saturating_sub(u.rage as i16);
                        let delta = u.change_rage(need);
                        if delta != 0 {
                            events.push(BattleEvent::RageChanged { target: r, delta });
                        }
                    }
                }
            }
            "damage_plus_20" => {
                labels.push("灵锋增幅(+20%伤害)");
                for &r in &hero_refs {
                    if let Some(u) = engine.units.get_mut(&unit_key(r)) {
                        apply_or_refresh_status(&mut u.statuses, "taixu_dmg_up", 99, 20);
                    }
                }
            }
            _ => {}
        }
    }

    events.push(BattleEvent::MechanicTriggered {
        rule_id: "taixu_blessing_active".into(),
        banner: format!(
            "【太虚祝福】迷雾祝福已入体（{}）！优先斩杀真身可令残余幻影瞬间坍缩！",
            labels.join(" · ")
        ),
        affected_units: hero_refs,
    });
}

/// 太虚秘境：真身阵亡时所有存活或未退场的幻影立即坍缩退场。
pub(super) fn on_taixu_unit_defeated(
    engine: &mut BattleEngine,
    defeated: UnitRef,
    side: BattleSide,
    true_body_slot: u8,
    phantom_slots: &[u8],
    events: &mut Vec<BattleEvent>,
) {
    if defeated.side != side || defeated.slot != true_body_slot {
        return;
    }
    let mut collapsed = Vec::new();
    for &pslot in phantom_slots {
        let pref = UnitRef { side, slot: pslot };
        if let Some(u) = engine.units.get_mut(&unit_key(pref)) {
            if !u.departed {
                let was_alive = u.alive;
                u.alive = false;
                u.hp = 0;
                u.shield = 0;
                u.statuses.clear();
                u.departed = true;
                collapsed.push((pref, was_alive));
            }
        }
    }
    if collapsed.is_empty() {
        return;
    }
    let refs: Vec<UnitRef> = collapsed.iter().map(|(r, _)| *r).collect();
    events.push(BattleEvent::MechanicTriggered {
        rule_id: "taixu_phantoms_collapsed".into(),
        banner: format!(
            "【斩真破幻】秘境真身伏诛，{} 具太虚幻影瞬间坍缩退场！",
            refs.len()
        ),
        affected_units: refs,
    });
    for (pref, was_alive) in collapsed {
        if was_alive {
            events.push(BattleEvent::UnitDefeated { unit: pref });
        }
        events.push(BattleEvent::UnitExitedField {
            unit: pref,
            reason: UnitExitReason::PhantomCollapsed,
        });
    }
}

/// 九重问道塔开局注入楼层词缀（疾风/坚壁/破法/连斩）。
pub(super) fn run_tower_start_of_turn(
    engine: &mut BattleEngine,
    side: BattleSide,
    floor: u8,
    ramp_start_turn: u16,
    floor_affix: &str,
    events: &mut Vec<BattleEvent>,
) {
    if engine.encounter_state.tower_affix_applied || engine.turn() != 1 {
        return;
    }
    engine.encounter_state.tower_affix_applied = true;

    let targets: Vec<UnitRef> = engine
        .units
        .values()
        .filter(|u| u.unit_ref.side == side && u.alive && !u.departed)
        .map(|u| u.unit_ref)
        .collect();

    for &r in &targets {
        if let Some(u) = engine.units.get_mut(&unit_key(r)) {
            match floor_affix {
                "疾风" => apply_or_refresh_status(&mut u.statuses, "tower_swift_affix", 99, 15),
                "坚壁" => {
                    let sh = ((u.stats.hp as f32) * 0.18).round().max(200.0) as u32;
                    u.shield = u.shield.saturating_add(sh);
                    apply_or_refresh_status(&mut u.statuses, "shield", 3, sh);
                }
                "破法" => apply_or_refresh_status(&mut u.statuses, "matk_mdef_up", 99, 15),
                "连斩" => apply_or_refresh_status(&mut u.statuses, "ally_patk_up", 99, 15),
                _ => {}
            }
        }
    }

    events.push(BattleEvent::MechanicTriggered {
        rule_id: "tower_floor_affix".into(),
        banner: format!(
            "【问道第{floor}层·{floor_affix}】塔卫激活「{floor_affix}」层缀，第{ramp_start_turn}回合起叠层「问道剑意」，宜速战速决！"
        ),
        affected_units: targets,
    });
}

/// 九重问道塔回合末叠层「问道剑意」（限时增速增伤压迫）。
pub(super) fn run_tower_end_of_turn(
    engine: &mut BattleEngine,
    side: BattleSide,
    ramp_start_turn: u16,
    atk_pct_per_turn: u32,
    events: &mut Vec<BattleEvent>,
) {
    if engine.turn() < ramp_start_turn {
        return;
    }
    let targets: Vec<UnitRef> = engine
        .units
        .values()
        .filter(|u| u.unit_ref.side == side && u.alive && !u.departed)
        .map(|u| u.unit_ref)
        .collect();
    if targets.is_empty() {
        return;
    }
    engine.encounter_state.tower_intent_stacks =
        engine.encounter_state.tower_intent_stacks.saturating_add(1).min(6);
    let stacks = engine.encounter_state.tower_intent_stacks;
    let total_pct = (stacks as u32).saturating_mul(atk_pct_per_turn.max(5));
    for &r in &targets {
        if let Some(u) = engine.units.get_mut(&unit_key(r)) {
            apply_or_refresh_status(&mut u.statuses, "tower_sword_intent", 99, total_pct);
        }
    }
    events.push(BattleEvent::MechanicTriggered {
        rule_id: "tower_sword_intent".into(),
        banner: format!(
            "【问道剑意·第{stacks}重】塔卫战意沸腾，全攻+{total_pct}%、速度+{}%！",
            total_pct / 2
        ),
        affected_units: targets,
    });
}

/// 灵舟护航开局播报护舟生存目标。
pub(super) fn run_convoy_start_of_turn(
    engine: &mut BattleEngine,
    protect_side: BattleSide,
    escort_slot: u8,
    survive_turns: u16,
    events: &mut Vec<BattleEvent>,
) {
    if engine.encounter_state.convoy_started_announced || engine.turn() != 1 {
        return;
    }
    engine.encounter_state.convoy_started_announced = true;
    let escort_ref = UnitRef {
        side: protect_side,
        slot: escort_slot,
    };
    events.push(BattleEvent::MechanicTriggered {
        rule_id: "convoy_escort_start".into(),
        banner: format!(
            "【灵舟护航】守护「聚灵宝舟」撑过 {survive_turns} 回合即可突围脱险（或全歼劫匪）；宝舟损毁则护航失败！"
        ),
        affected_units: vec![escort_ref],
    });
}

/// 灵舟护航回合末检查是否满回合突围脱险。
pub(super) fn run_convoy_end_of_turn(
    engine: &mut BattleEngine,
    protect_side: BattleSide,
    escort_slot: u8,
    survive_turns: u16,
    events: &mut Vec<BattleEvent>,
) {
    let escort_ref = UnitRef {
        side: protect_side,
        slot: escort_slot,
    };
    let alive = engine
        .units
        .get(&unit_key(escort_ref))
        .is_some_and(|u| u.alive && !u.departed);
    if !alive {
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "convoy_escort_destroyed".into(),
            banner: "【灵舟倾覆】聚灵宝舟遭劫匪击毁，本次护航失利！".into(),
            affected_units: vec![escort_ref],
        });
        return;
    }
    if engine.turn() >= survive_turns {
        engine.encounter_state.convoy_survived_won = true;
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "convoy_escort_survived".into(),
            banner: format!(
                "【灵舟突围】聚灵宝舟稳健撑过第 {survive_turns} 回合，成功冲破劫匪截杀！"
            ),
            affected_units: vec![escort_ref],
        });
    }
}

/// 论道演武开局播报本场抽取的战术考题。
pub(super) fn run_sparring_start_of_turn(
    engine: &mut BattleEngine,
    player_side: BattleSide,
    trial_kind: &str,
    events: &mut Vec<BattleEvent>,
) {
    if engine.turn() != 1 {
        return;
    }
    let (title, hint) = match trial_kind {
        "cleanse_counter" => ("破封反制考", "使用解封技能或丹药化解控制"),
        "rage_denial" => ("控怒断大考", "削减敌方战意或施放战术法器"),
        "focus_execute" => ("集火点杀考", "集火击杀任意敌方演武傀儡"),
        _ => ("援护守卫考", "触发保护/防御/治疗稳固己方阵线"),
    };
    let allies: Vec<UnitRef> = engine
        .units
        .values()
        .filter(|u| u.unit_ref.side == player_side && u.alive && !u.departed && !u.is_pet)
        .map(|u| u.unit_ref)
        .collect();
    events.push(BattleEvent::MechanicTriggered {
        rule_id: format!("dao_sparring_trial:{trial_kind}"),
        banner: format!("【论道考题·{title}】{hint}即可累积悟道分，满分解锁「演武悟道」全队增幅！"),
        affected_units: allies,
    });
}

/// 论道演武回合末统计玩家本回合达成的考题动作并授予「演武悟道」。
pub(super) fn run_sparring_end_of_turn(
    engine: &mut BattleEngine,
    player_side: BattleSide,
    trial_kind: &str,
    target_score: u8,
    events: &mut Vec<BattleEvent>,
) {
    if engine.encounter_state.sparring_enlightened {
        return;
    }
    let start_idx = events
        .iter()
        .rposition(|e| matches!(e, BattleEvent::TurnStarted { .. }))
        .unwrap_or(0);
    let mut gained = 0u8;
    for ev in &events[start_idx..] {
        let hit = match (trial_kind, ev) {
            ("cleanse_counter", BattleEvent::StatusCleansed { actor, .. }) => {
                actor.side == player_side
            }
            ("cleanse_counter", BattleEvent::MedicineApplied { actor, succeeded: true, .. }) => {
                actor.side == player_side
            }
            ("rage_denial", BattleEvent::RageChanged { target, delta }) => {
                target.side != player_side && *delta < 0
            }
            ("rage_denial", BattleEvent::ArtifactCast { actor, .. }) => actor.side == player_side,
            ("focus_execute", BattleEvent::UnitDefeated { unit }) => unit.side != player_side,
            (_, BattleEvent::DamageDealt { protected_by: Some(p), .. }) => p.side == player_side,
            (_, BattleEvent::UnitDefended { unit }) => unit.side == player_side,
            (_, BattleEvent::Healed { actor, amount, .. }) => {
                actor.side == player_side && *amount > 0
            }
            _ => false,
        };
        if hit {
            gained = gained.saturating_add(1);
        }
    }
    if gained == 0 {
        return;
    }
    engine.encounter_state.sparring_score =
        engine.encounter_state.sparring_score.saturating_add(gained);
    let need = target_score.max(1);
    if engine.encounter_state.sparring_score >= need {
        engine.encounter_state.sparring_enlightened = true;
        let allies: Vec<UnitRef> = engine
            .units
            .values()
            .filter(|u| u.unit_ref.side == player_side && u.alive && !u.departed && !u.is_pet)
            .map(|u| u.unit_ref)
            .collect();
        for &r in &allies {
            if let Some(u) = engine.units.get_mut(&unit_key(r)) {
                apply_or_refresh_status(&mut u.statuses, "sparring_enlightened", 99, 20);
                let delta = u.change_rage(25);
                if delta != 0 {
                    events.push(BattleEvent::RageChanged { target: r, delta });
                }
            }
        }
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "dao_sparring_enlightened".into(),
            banner: "【演武悟道】战术考题达标！全队获得「演武悟道」（伤害+20%、战意+25）！".into(),
            affected_units: allies,
        });
    }
}
