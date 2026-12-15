//! Deterministic, zero-IO pure-functional encounter rule engine for the 7 distinct daily modes.
//!
//! Serialized inside `BattleInitState` & `BattleEngine` so live servers, offline simulations,
//! AI lookahead, and SHA-256 battle replays stay 100% bit-identical.

mod daily_modes;
mod star_hexagram;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::unit::BattleUnitInit;

/// Declarative per-battle encounter rule distinguishing each daily gameplay mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncounterRule {
    /// 二十八宿（星宿）：1 主怪 + 2 护法必须同回合同时死亡；
    /// 回合末若主怪倒地且任一护法存活 -> 护法拉起主怪；
    /// 若主怪存活且任一护法倒地 -> 主怪拉起所有死亡护法；
    /// 若三人同回合全部倒地 -> 三元星阵崩碎，三人立即退场。
    StarMansionTriadRevive {
        side: BattleSide,
        boss_slot: u8,
        guardian_slots: [u8; 2],
        revive_hp_pct: u8,
    },
    /// 六十四卦：奇阳物免法易伤 ↔ 偶阴法免物易伤；击破当回合对应阵眼立即破盾并挂「破卦虚弱」；
    /// 每 `recast_interval` 回合末若卦主存活则重铸一枚残血阵眼。
    HexagramPolarityCycle {
        side: BattleSide,
        sovereign_slot: u8,
        yang_node_slot: u8,
        yin_node_slot: u8,
        vulnerability_pct: u32,
        recast_interval: u16,
    },
    /// 太虚秘境：开局将迷雾探索祝福注入我方；斩杀真身瞬间令全部残余幻影坍缩退场。
    TaixuPhantomLink {
        side: BattleSide,
        true_body_slot: u8,
        phantom_slots: Vec<u8>,
        player_side: BattleSide,
        blessings: Vec<String>,
    },
    /// 九重问道塔：开局施加楼层四大词缀之一；自 `ramp_start_turn` 回合起每回合末叠层「问道剑意」。
    TowerSwordIntentRamp {
        side: BattleSide,
        floor: u8,
        ramp_start_turn: u16,
        atk_pct_per_turn: u32,
        floor_affix: String,
    },
    /// 灵舟护航：守护我方「聚灵宝舟」撑过 `survive_turns` 回合即脱险胜，灵舟阵亡立即判负。
    ConvoyEscortSurvival {
        protect_side: BattleSide,
        escort_slot: u8,
        survive_turns: u16,
    },
    /// 论道演武：实时监测玩家战术考题动作（破封/断怒/点杀/援护），达标解锁全队「演武悟道」。
    DaoSparringTrial {
        player_side: BattleSide,
        trial_kind: String,
        target_score: u8,
    },
}

/// Pure serializable runtime progress for active `EncounterRule`s inside `BattleEngine`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncounterRuntimeState {
    #[serde(default)]
    pub triad_broken: bool,
    #[serde(default)]
    pub hexagram_node_templates: Vec<(u8, BattleUnitInit)>,
    #[serde(default)]
    pub taixu_blessings_applied: bool,
    #[serde(default)]
    pub tower_affix_applied: bool,
    #[serde(default)]
    pub tower_intent_stacks: u8,
    #[serde(default)]
    pub sparring_score: u8,
    #[serde(default)]
    pub sparring_enlightened: bool,
    #[serde(default)]
    pub convoy_started_announced: bool,
    #[serde(default)]
    pub convoy_survived_won: bool,
}

/// Pure constructor seeding template snapshots needed by dynamic respawn rules (e.g. Hexagram nodes).
pub fn init_encounter_runtime(
    rules: &[EncounterRule],
    init_units: &[BattleUnitInit],
) -> EncounterRuntimeState {
    let mut state = EncounterRuntimeState::default();
    for rule in rules {
        if let EncounterRule::HexagramPolarityCycle {
            side,
            yang_node_slot,
            yin_node_slot,
            ..
        } = rule
        {
            for &slot in &[*yang_node_slot, *yin_node_slot] {
                if let Some(tpl) = init_units
                    .iter()
                    .find(|u| u.unit_ref.side == *side && u.unit_ref.slot == slot)
                {
                    state.hexagram_node_templates.push((slot, tpl.clone()));
                }
            }
        }
    }
    state
}

/// Dispatch all start-of-turn encounter hooks right after `BattleEvent::TurnStarted`.
pub fn run_start_of_turn_rules(
    engine: &mut BattleEngine,
    _data: &GameData,
    events: &mut Vec<BattleEvent>,
) {
    let rules = engine.encounter_rules().to_vec();
    for rule in &rules {
        match rule {
            EncounterRule::HexagramPolarityCycle {
                side,
                sovereign_slot,
                yang_node_slot,
                yin_node_slot,
                ..
            } => {
                star_hexagram::run_hexagram_start_of_turn(
                    engine,
                    *side,
                    *sovereign_slot,
                    *yang_node_slot,
                    *yin_node_slot,
                    events,
                );
            }
            EncounterRule::TaixuPhantomLink {
                player_side,
                blessings,
                ..
            } => {
                daily_modes::run_taixu_start_of_turn(engine, *player_side, blessings, events);
            }
            EncounterRule::TowerSwordIntentRamp {
                side,
                floor,
                ramp_start_turn,
                floor_affix,
                ..
            } => {
                daily_modes::run_tower_start_of_turn(
                    engine,
                    *side,
                    *floor,
                    *ramp_start_turn,
                    floor_affix,
                    events,
                );
            }
            EncounterRule::ConvoyEscortSurvival {
                protect_side,
                escort_slot,
                survive_turns,
            } => {
                daily_modes::run_convoy_start_of_turn(
                    engine,
                    *protect_side,
                    *escort_slot,
                    *survive_turns,
                    events,
                );
            }
            EncounterRule::DaoSparringTrial {
                player_side,
                trial_kind,
                ..
            } => {
                daily_modes::run_sparring_start_of_turn(engine, *player_side, trial_kind, events);
            }
            EncounterRule::StarMansionTriadRevive { .. } => {}
        }
    }
}

/// Dispatch death-reactive encounter hooks immediately after a unit is defeated.
pub fn on_unit_defeated_rules(
    engine: &mut BattleEngine,
    defeated: UnitRef,
    events: &mut Vec<BattleEvent>,
) {
    let rules = engine.encounter_rules().to_vec();
    for rule in &rules {
        match rule {
            EncounterRule::HexagramPolarityCycle {
                side,
                sovereign_slot,
                yang_node_slot,
                yin_node_slot,
                vulnerability_pct,
                ..
            } => {
                star_hexagram::on_hexagram_unit_defeated(
                    engine,
                    defeated,
                    *side,
                    *sovereign_slot,
                    *yang_node_slot,
                    *yin_node_slot,
                    *vulnerability_pct,
                    events,
                );
            }
            EncounterRule::TaixuPhantomLink {
                side,
                true_body_slot,
                phantom_slots,
                ..
            } => {
                daily_modes::on_taixu_unit_defeated(
                    engine,
                    defeated,
                    *side,
                    *true_body_slot,
                    phantom_slots,
                    events,
                );
            }
            _ => {}
        }
    }
}

/// Dispatch all end-of-turn encounter hooks right after DoT/status ticks and BEFORE `check_victory`.
pub fn run_end_of_turn_rules(
    engine: &mut BattleEngine,
    data: &GameData,
    events: &mut Vec<BattleEvent>,
) {
    if engine.retreated_side().is_some() {
        return;
    }
    let rules = engine.encounter_rules().to_vec();
    for rule in &rules {
        match rule {
            EncounterRule::StarMansionTriadRevive {
                side,
                boss_slot,
                guardian_slots,
                revive_hp_pct,
            } => {
                star_hexagram::resolve_star_mansion_triad_end_of_turn(
                    engine,
                    *side,
                    *boss_slot,
                    *guardian_slots,
                    *revive_hp_pct,
                    events,
                );
            }
            EncounterRule::HexagramPolarityCycle {
                side,
                sovereign_slot,
                yang_node_slot,
                yin_node_slot,
                recast_interval,
                ..
            } => {
                star_hexagram::run_hexagram_end_of_turn(
                    engine,
                    data,
                    *side,
                    *sovereign_slot,
                    *yang_node_slot,
                    *yin_node_slot,
                    *recast_interval,
                    events,
                );
            }
            EncounterRule::TowerSwordIntentRamp {
                side,
                ramp_start_turn,
                atk_pct_per_turn,
                ..
            } => {
                daily_modes::run_tower_end_of_turn(
                    engine,
                    *side,
                    *ramp_start_turn,
                    *atk_pct_per_turn,
                    events,
                );
            }
            EncounterRule::ConvoyEscortSurvival {
                protect_side,
                escort_slot,
                survive_turns,
            } => {
                daily_modes::run_convoy_end_of_turn(
                    engine,
                    *protect_side,
                    *escort_slot,
                    *survive_turns,
                    events,
                );
            }
            EncounterRule::DaoSparringTrial {
                player_side,
                trial_kind,
                target_score,
            } => {
                daily_modes::run_sparring_end_of_turn(
                    engine,
                    *player_side,
                    trial_kind,
                    *target_score,
                    events,
                );
            }
            EncounterRule::TaixuPhantomLink { .. } => {}
        }
    }
}

/// Return true if a special lose condition already terminated the battle mid-turn (e.g. escort destroyed).
pub fn is_special_battle_terminated(engine: &BattleEngine) -> bool {
    for rule in engine.encounter_rules() {
        if let EncounterRule::ConvoyEscortSurvival {
            protect_side,
            escort_slot,
            ..
        } = rule
        {
            let escort_ref = UnitRef {
                side: *protect_side,
                slot: *escort_slot,
            };
            let escort_alive = engine
                .units
                .get(&unit_key(escort_ref))
                .is_some_and(|u| u.alive && !u.departed);
            if !escort_alive {
                return true;
            }
        }
    }
    false
}

/// Evaluate special encounter win/loss conditions ahead of standard side-wipe detection.
pub fn check_special_victory(engine: &BattleEngine) -> Option<Option<BattleSide>> {
    for rule in engine.encounter_rules() {
        if let EncounterRule::ConvoyEscortSurvival {
            protect_side,
            escort_slot,
            survive_turns,
        } = rule
        {
            let escort_ref = UnitRef {
                side: *protect_side,
                slot: *escort_slot,
            };
            let escort_alive = engine
                .units
                .get(&unit_key(escort_ref))
                .is_some_and(|u| u.alive && !u.departed);
            if !escort_alive {
                return Some(Some(opposite_side(*protect_side)));
            }
            if engine.turn() >= *survive_turns || engine.encounter_state.convoy_survived_won {
                return Some(Some(*protect_side));
            }
        }
    }
    None
}
