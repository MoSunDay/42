//! Pure encounter rule handlers for 二十八宿 (Star Mansions Triad Simultaneous-Death Revival)
//! and 六十四卦 (Hexagram Polarity Cycle + Node Shatter Exposure + Node Recast).

use game_data::GameData;
use shared_proto::{BattleEvent, BattleSide, DeathExitPolicy, UnitExitReason, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::status::apply_or_refresh_status;
use crate::battle::unit::BattleUnit;

/// 二十八宿（星宿）三元同陨结算：
/// - 若主怪与双护法同回合全部倒地 -> 破阵，三人立即退场且永不再起；
/// - 若主怪倒地且至少 1 名护法存活 -> 存活护法拉起主怪；
/// - 若主怪存活且 1~2 名护法倒地 -> 主怪拉起所有死亡护法。
pub(super) fn resolve_star_mansion_triad_end_of_turn(
    engine: &mut BattleEngine,
    side: BattleSide,
    boss_slot: u8,
    guardian_slots: [u8; 2],
    revive_hp_pct: u8,
    events: &mut Vec<BattleEvent>,
) {
    if engine.encounter_state.triad_broken {
        return;
    }

    let boss_ref = UnitRef {
        side,
        slot: boss_slot,
    };
    let guard_refs = [
        UnitRef {
            side,
            slot: guardian_slots[0],
        },
        UnitRef {
            side,
            slot: guardian_slots[1],
        },
    ];

    let boss_exists = engine
        .units
        .get(&unit_key(boss_ref))
        .is_some_and(|u| !u.departed);
    let boss_alive = engine
        .units
        .get(&unit_key(boss_ref))
        .is_some_and(|u| u.alive && !u.departed);

    let mut living_guards = Vec::new();
    let mut dead_guards = Vec::new();
    for g in guard_refs {
        if let Some(u) = engine.units.get(&unit_key(g)) {
            if u.departed {
                continue;
            }
            if u.alive {
                living_guards.push(g);
            } else {
                dead_guards.push(g);
            }
        }
    }

    if !boss_exists && living_guards.is_empty() && dead_guards.is_empty() {
        engine.encounter_state.triad_broken = true;
        return;
    }

    // Case 1: All three (main boss + both guardians) are dead simultaneously -> shatter triad & exit!
    if !boss_alive && living_guards.is_empty() {
        engine.encounter_state.triad_broken = true;
        let mut exited = Vec::new();
        for uref in [boss_ref, guard_refs[0], guard_refs[1]] {
            if let Some(u) = engine.units.get_mut(&unit_key(uref)) {
                if !u.departed {
                    u.alive = false;
                    u.hp = 0;
                    u.shield = 0;
                    u.statuses.clear();
                    u.departed = true;
                    exited.push(uref);
                }
            }
        }
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "star_triad_broken".into(),
            banner: "【星宿同陨】主怪与双护法同回合俱灭，三元共生星阵彻底崩碎！".into(),
            affected_units: exited.clone(),
        });
        for uref in exited {
            events.push(BattleEvent::UnitExitedField {
                unit: uref,
                reason: UnitExitReason::LinkedGroupWiped,
            });
        }
        return;
    }

    let pct = revive_hp_pct.clamp(10, 100) as u64;

    // Case 2: Main boss is dead while at least one guardian survived -> guardian revives main boss!
    if !boss_alive && boss_exists && !living_guards.is_empty() {
        let reviver = living_guards[0];
        if let Some(boss) = engine.units.get_mut(&unit_key(boss_ref)) {
            let hp = ((boss.stats.hp as u64 * pct) / 100).max(1) as u32;
            let boss_name = boss.name.clone();
            boss.alive = true;
            boss.hp = hp.min(boss.stats.hp).max(1);
            boss.shield = 0;
            boss.statuses.retain(|s| {
                !matches!(
                    s.key.as_str(),
                    "anti_heal" | "burn" | "poison" | "bleed" | "seal_both" | "seal_magic_and_shred"
                )
            });
            let restored = boss.hp;
            events.push(BattleEvent::MechanicTriggered {
                rule_id: "star_guardian_revive_boss".into(),
                banner: format!(
                    "【护法唤主】存活护法引动星力，回合末拉起主怪「{}」！须主怪与双护法同回合俱灭！",
                    boss_name
                ),
                affected_units: vec![reviver, boss_ref],
            });
            events.push(BattleEvent::Revived {
                actor: reviver,
                target: boss_ref,
                hp_restored: restored,
            });
        }
        return;
    }

    // Case 3: Main boss is alive while 1 or 2 guardians died -> main boss revives all dead guardians!
    if boss_alive && !dead_guards.is_empty() {
        let boss_name = engine
            .units
            .get(&unit_key(boss_ref))
            .map(|u| u.name.clone())
            .unwrap_or_else(|| "星宿真君".into());
        let mut affected = vec![boss_ref];
        affected.extend(dead_guards.iter().copied());
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "star_boss_revive_guardians".into(),
            banner: format!(
                "【星君续命】主怪「{}」引动星辉，回合末拉起 {} 名陨落护法！",
                boss_name,
                dead_guards.len()
            ),
            affected_units: affected,
        });
        for dg in dead_guards {
            if let Some(guard) = engine.units.get_mut(&unit_key(dg)) {
                let hp = ((guard.stats.hp as u64 * pct) / 100).max(1) as u32;
                guard.alive = true;
                guard.hp = hp.min(guard.stats.hp).max(1);
                guard.shield = 0;
                guard.statuses.retain(|s| {
                    !matches!(
                        s.key.as_str(),
                        "anti_heal" | "burn" | "poison" | "bleed" | "seal_both"
                    )
                });
                let restored = guard.hp;
                events.push(BattleEvent::Revived {
                    actor: boss_ref,
                    target: dg,
                    hp_restored: restored,
                });
            }
        }
    }
}

/// 六十四卦回合初极性切换：奇数回合阳卦（物免+法易伤，依阳阵眼）；偶数回合阴卦（法免+物易伤，依阴阵眼）。
pub(super) fn run_hexagram_start_of_turn(
    engine: &mut BattleEngine,
    side: BattleSide,
    sovereign_slot: u8,
    yang_node_slot: u8,
    yin_node_slot: u8,
    events: &mut Vec<BattleEvent>,
) {
    let sov_ref = UnitRef {
        side,
        slot: sovereign_slot,
    };
    let sov_alive = engine
        .units
        .get(&unit_key(sov_ref))
        .is_some_and(|u| u.alive && !u.departed);
    if !sov_alive {
        return;
    }

    let is_yang = engine.turn() % 2 == 1;
    let node_ref = UnitRef {
        side,
        slot: if is_yang { yang_node_slot } else { yin_node_slot },
    };
    let node_alive = engine
        .units
        .get(&unit_key(node_ref))
        .is_some_and(|u| u.alive && !u.departed);

    if let Some(sov) = engine.units.get_mut(&unit_key(sov_ref)) {
        sov.statuses.retain(|s| {
            !matches!(
                s.key.as_str(),
                "hexagram_yang_ward"
                    | "hexagram_yin_ward"
                    | "hexagram_yang_magic_vuln"
                    | "hexagram_yin_phys_vuln"
            )
        });
        if node_alive {
            if is_yang {
                apply_or_refresh_status(&mut sov.statuses, "hexagram_yang_ward", 1, 100);
                apply_or_refresh_status(&mut sov.statuses, "hexagram_yang_magic_vuln", 1, 25);
            } else {
                apply_or_refresh_status(&mut sov.statuses, "hexagram_yin_ward", 1, 100);
                apply_or_refresh_status(&mut sov.statuses, "hexagram_yin_phys_vuln", 1, 25);
            }
        }
    }

    if node_alive {
        let (rule_id, banner) = if is_yang {
            (
                "hexagram_yang_polarity",
                "【阳卦流转】卦主受「阳阵眼」庇护：本回合免疫物理、法术承伤+25%，击破阳阵眼可立破其盾！",
            )
        } else {
            (
                "hexagram_yin_polarity",
                "【阴卦流转】卦主受「阴阵眼」庇护：本回合免疫法术、物理承伤+25%，击破阴阵眼可立破其盾！",
            )
        };
        events.push(BattleEvent::MechanicTriggered {
            rule_id: rule_id.into(),
            banner: banner.into(),
            affected_units: vec![sov_ref, node_ref],
        });
    } else {
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "hexagram_node_missing".into(),
            banner: format!(
                "【卦象缺损】{}阵眼已碎，卦主本回合无法展开极性免疫护盾！",
                if is_yang { "阳" } else { "阴" }
            ),
            affected_units: vec![sov_ref],
        });
    }
}

/// 击破当回合对应阵眼时立刻解除卦主极性免疫并施加「破卦虚弱」。
#[allow(clippy::too_many_arguments)]
pub(super) fn on_hexagram_unit_defeated(
    engine: &mut BattleEngine,
    defeated: UnitRef,
    side: BattleSide,
    sovereign_slot: u8,
    yang_node_slot: u8,
    yin_node_slot: u8,
    vulnerability_pct: u32,
    events: &mut Vec<BattleEvent>,
) {
    if defeated.side != side {
        return;
    }
    let is_yang_node = defeated.slot == yang_node_slot;
    let is_yin_node = defeated.slot == yin_node_slot;
    if !is_yang_node && !is_yin_node {
        return;
    }
    let sov_ref = UnitRef {
        side,
        slot: sovereign_slot,
    };
    let Some(sov) = engine.units.get_mut(&unit_key(sov_ref)) else {
        return;
    };
    if !sov.alive || sov.departed {
        return;
    }
    if is_yang_node {
        sov.statuses.retain(|s| s.key != "hexagram_yang_ward");
    }
    if is_yin_node {
        sov.statuses.retain(|s| s.key != "hexagram_yin_ward");
    }
    let vuln = vulnerability_pct.clamp(10, 60);
    apply_or_refresh_status(&mut sov.statuses, "hexagram_exposed", 2, vuln);
    events.push(BattleEvent::StatusApplied {
        actor: defeated,
        target: sov_ref,
        status_key: "hexagram_exposed".into(),
        turns: 2,
        resisted: false,
    });
    events.push(BattleEvent::MechanicTriggered {
        rule_id: "hexagram_node_shattered".into(),
        banner: format!(
            "【破阵断卦】{}阵眼碎裂！卦主极性护盾崩解，陷入「破卦虚弱」(承伤+{vuln}%)！",
            if is_yang_node { "阳" } else { "阴" }
        ),
        affected_units: vec![defeated, sov_ref],
    });
}

/// 每 `recast_interval` 回合末若卦主仍存活且存在已退场阵眼，则重铸一枚 55% 血量阵眼。
#[allow(clippy::too_many_arguments)]
pub(super) fn run_hexagram_end_of_turn(
    engine: &mut BattleEngine,
    data: &GameData,
    side: BattleSide,
    sovereign_slot: u8,
    yang_node_slot: u8,
    yin_node_slot: u8,
    recast_interval: u16,
    events: &mut Vec<BattleEvent>,
) {
    if recast_interval == 0 || !engine.turn().is_multiple_of(recast_interval) {
        return;
    }
    let sov_ref = UnitRef {
        side,
        slot: sovereign_slot,
    };
    let sov_alive = engine
        .units
        .get(&unit_key(sov_ref))
        .is_some_and(|u| u.alive && !u.departed);
    if !sov_alive {
        return;
    }

    for target_slot in [yang_node_slot, yin_node_slot] {
        let uref = UnitRef {
            side,
            slot: target_slot,
        };
        let is_missing = engine
            .units
            .get(&unit_key(uref))
            .is_none_or(|u| !u.alive || u.departed);
        if !is_missing {
            continue;
        }
        let Some(mut tpl) = engine
            .encounter_state
            .hexagram_node_templates
            .iter()
            .find(|(s, _)| *s == target_slot)
            .map(|(_, init)| init.clone())
        else {
            continue;
        };
        tpl.initial_hp = Some(((tpl.stats.hp as u64 * 55) / 100).max(1) as u32);
        tpl.death_policy = DeathExitPolicy::ExitOnDeath;
        tpl.pet_roster.clear();
        let unit = BattleUnit::from_init(tpl, data);
        let snap = unit.to_snapshot();
        let node_name = unit.name.clone();
        engine.units.insert(unit_key(uref), unit);
        events.push(BattleEvent::UnitSpawned {
            unit: Box::new(snap),
            reason: "hexagram_recast".into(),
        });
        events.push(BattleEvent::MechanicTriggered {
            rule_id: "hexagram_node_recast".into(),
            banner: format!("【八卦重铸】卦主引动爻象，重铸了「{}」（55%气血）！", node_name),
            affected_units: vec![sov_ref, uref],
        });
        break;
    }
}
