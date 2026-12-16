//! Read-only battlefield tactical feature extraction (`BattleFeatures`).

use std::collections::BTreeMap;

use game_core::battle::{
    has_status, is_anti_heal, is_confused, is_magic_immune, is_phys_immune, is_resting,
    is_seal_immune, is_sealed_all, is_sealed_artifact, is_sealed_magic, is_sealed_medicine,
    opposite_side, unit_key, BattleEngine,
};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleSide, UnitRef};

/// Pre-extracted read-only combat feature vector for one unit on the battlefield.
#[derive(Debug, Clone)]
pub struct UnitFeature {
    pub unit_ref: UnitRef,
    pub side: BattleSide,
    pub is_pet: bool,
    pub class_id: Option<ClassId>,
    pub alive: bool,
    pub hp: u32,
    pub max_hp: u32,
    pub hp_pct: f32,
    pub mp: u32,
    pub max_mp: u32,
    pub mp_pct: f32,
    pub rage: u16,
    pub shield: u32,
    pub effective_speed: f32,
    pub effective_patk: f32,
    pub effective_pdef: f32,
    pub effective_matk: f32,
    pub effective_mdef: f32,
    pub is_sealed_all: bool,
    pub is_sealed_magic: bool,
    pub is_sealed_artifact: bool,
    pub is_sealed_medicine: bool,
    pub is_confused: bool,
    pub is_resting: bool,
    pub is_anti_heal: bool,
    pub is_seal_immune: bool,
    pub is_phys_immune: bool,
    pub is_magic_immune: bool,
    pub is_stealthed: bool,
    pub has_perception: bool,
    pub is_taunting: bool,
    pub has_magic_ward: bool,
    pub has_phys_ward: bool,
    pub has_debuff: bool,
    pub predicted_major_artifact_ready: bool,
    pub is_corpse_camp_priority: bool,
    pub medicines_used: u8,
    pub turn_medicines_taken: u8,
    pub summons_used: u8,
    pub pet_skills: Vec<String>,
    pub pet_burn_active: bool,
    pub threat_score: f32,
}

impl UnitFeature {
    pub fn is_any_sealed(&self) -> bool {
        self.is_sealed_all
            || self.is_sealed_magic
            || self.is_confused
            || self.is_sealed_artifact
            || self.is_sealed_medicine
    }

    pub fn effective_ehp(&self) -> u32 {
        self.hp.saturating_add(self.shield)
    }
}

/// Aggregate side-level tactical summary used by utility rules.
#[derive(Debug, Clone, Default)]
pub struct SideSummary {
    pub alive_heroes: usize,
    pub dead_heroes: usize,
    pub alive_pets: usize,
    pub avg_hp_pct: f32,
    pub sealed_heroes: usize,
    pub debuffed_heroes: usize,
    pub low_hp_allies: usize,      // < 50% HP
    pub critical_hp_allies: usize, // < 30% HP
    pub has_magic_ward: bool,
    pub has_phys_ward: bool,
    pub magic_dps_count: usize,
    pub phys_dps_count: usize,
}

/// Complete read-only snapshot of battlefield state extracted once per AI planning step.
#[derive(Debug, Clone)]
pub struct BattleFeatures {
    pub turn: u16,
    pub context: BattleContext,
    pub my_side: BattleSide,
    pub enemy_side: BattleSide,
    pub units: BTreeMap<(u8, u8), UnitFeature>,
    pub speed_order_estimate: Vec<UnitRef>,
    pub my_summary: SideSummary,
    pub enemy_summary: SideSummary,
}

impl BattleFeatures {
    pub fn extract(engine: &BattleEngine, _data: &GameData, my_side: BattleSide) -> Self {
        let enemy_side = opposite_side(my_side);
        let mut units = BTreeMap::new();
        let mut speed_pairs: Vec<(u64, UnitRef)> = Vec::new();

        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            for slot in 0..10u8 {
                let u_ref = UnitRef { side, slot };
                let Some(u) = engine.unit(u_ref) else {
                    continue;
                };
                let hp_pct = if u.stats.hp > 0 {
                    u.hp as f32 / u.stats.hp as f32
                } else {
                    0.0
                };
                let mp_pct = if u.stats.mp > 0 {
                    u.mp as f32 / u.stats.mp as f32
                } else {
                    0.0
                };
                let eff_spd = u.effective_speed();
                let eff_patk = u.effective_patk();
                let eff_matk = u.effective_matk();
                let sealed_all = is_sealed_all(&u.statuses);
                let sealed_magic = is_sealed_magic(&u.statuses);
                let sealed_art = is_sealed_artifact(&u.statuses);
                let sealed_med = is_sealed_medicine(&u.statuses);
                let confused = is_confused(&u.statuses);
                let resting = is_resting(&u.statuses);
                let anti_heal = is_anti_heal(&u.statuses);
                let has_debuff = u
                    .statuses
                    .iter()
                    .any(|s| game_core::is_debuff_status(&s.key));
                let predicted_major_artifact_ready =
                    u.alive && !u.is_pet && u.rage >= 115 && u.artifacts.equipped_count() > 0;
                // Freshly revived or wounded heroes with heavy injury (-70% heal) are prime corpse-camp targets
                let is_corpse_camp_priority =
                    u.alive && !u.is_pet && (hp_pct <= 0.35 || (anti_heal && hp_pct <= 0.55));

                let base_role_threat = match u.class_id {
                    Some(ClassId::Lingxu) => 92.0,
                    Some(ClassId::Jishi) => 88.0,
                    Some(ClassId::Tianjian) => 85.0,
                    Some(ClassId::Xuanlei) => 84.0,
                    None => 64.0,
                };
                let threat_score = if !u.alive {
                    0.0
                } else {
                    base_role_threat
                        + (eff_patk.max(eff_matk) / 40.0)
                        + if predicted_major_artifact_ready { 22.0 } else { 0.0 }
                        + if is_corpse_camp_priority { 18.0 } else { 0.0 }
                        + if u.pet_burn_active { 18.0 } else { 0.0 }
                        - if sealed_all || sealed_magic || confused { 25.0 } else { 0.0 }
                };

                let feat = UnitFeature {
                    unit_ref: u_ref,
                    side,
                    is_pet: u.is_pet,
                    class_id: u.class_id,
                    alive: u.alive,
                    hp: u.hp,
                    max_hp: u.stats.hp,
                    hp_pct,
                    mp: u.mp,
                    max_mp: u.stats.mp,
                    mp_pct,
                    rage: u.rage,
                    shield: u.shield,
                    effective_speed: eff_spd,
                    effective_patk: eff_patk,
                    effective_pdef: u.effective_pdef(),
                    effective_matk: eff_matk,
                    effective_mdef: u.effective_mdef(),
                    is_sealed_all: sealed_all,
                    is_sealed_magic: sealed_magic,
                    is_sealed_artifact: sealed_art,
                    is_sealed_medicine: sealed_med,
                    is_confused: confused,
                    is_resting: resting,
                    is_anti_heal: anti_heal,
                    is_seal_immune: is_seal_immune(&u.statuses),
                    is_phys_immune: is_phys_immune(&u.statuses),
                    is_magic_immune: is_magic_immune(&u.statuses),
                    is_stealthed: u.is_stealthed(),
                    has_perception: u.has_perception(),
                    is_taunting: u.is_taunting(),
                    has_magic_ward: has_status(&u.statuses, "magic_dmg_reduce"),
                    has_phys_ward: has_status(&u.statuses, "phys_dmg_reduce_and_shield"),
                    has_debuff,
                    predicted_major_artifact_ready,
                    is_corpse_camp_priority,
                    medicines_used: u.medicine_tracker.battle_used,
                    turn_medicines_taken: u.medicine_tracker.turn_used,
                    summons_used: u.summons_used,
                    pet_skills: u.pet_skills.clone(),
                    pet_burn_active: u.pet_burn_active,
                    threat_score,
                };

                if feat.alive {
                    speed_pairs.push(((eff_spd * 1000.0).round() as u64, u_ref));
                }
                units.insert(unit_key(u_ref), feat);
            }
        }

        speed_pairs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| unit_key(a.1).cmp(&unit_key(b.1))));
        let speed_order_estimate = speed_pairs.into_iter().map(|(_, u)| u).collect();

        let my_summary = summarize_side(&units, my_side);
        let enemy_summary = summarize_side(&units, enemy_side);

        Self {
            turn: engine.turn(),
            context: engine.context().clone(),
            my_side,
            enemy_side,
            units,
            speed_order_estimate,
            my_summary,
            enemy_summary,
        }
    }

    pub fn unit(&self, u: UnitRef) -> Option<&UnitFeature> {
        self.units.get(&unit_key(u))
    }

    pub fn alive_allies(&self) -> Vec<&UnitFeature> {
        self.units
            .values()
            .filter(|u| u.side == self.my_side && u.alive)
            .collect()
    }

    pub fn dead_allies(&self) -> Vec<&UnitFeature> {
        self.units
            .values()
            .filter(|u| u.side == self.my_side && !u.alive && !u.is_pet)
            .collect()
    }

    pub fn alive_enemies(&self) -> Vec<&UnitFeature> {
        self.units
            .values()
            .filter(|u| u.side == self.enemy_side && u.alive)
            .collect()
    }

    /// Alive enemies legally visible/targetable by `actor` (excluding stealthed foes unless `perception`).
    pub fn targetable_enemies_for(&self, actor: UnitRef) -> Vec<&UnitFeature> {
        let perception = self.unit(actor).is_some_and(|u| u.has_perception);
        self.units
            .values()
            .filter(|u| u.side == self.enemy_side && u.alive && (perception || !u.is_stealthed))
            .collect()
    }

    /// Alive allies ordered fastest -> slowest for sequential Blackboard coordination.
    pub fn ally_decision_order(&self) -> Vec<UnitRef> {
        self.speed_order_estimate
            .iter()
            .copied()
            .filter(|u| u.side == self.my_side)
            .collect()
    }
}

fn summarize_side(units: &BTreeMap<(u8, u8), UnitFeature>, side: BattleSide) -> SideSummary {
    let mut sum = SideSummary::default();
    let mut hp_pct_acc = 0.0f32;
    let mut alive_total = 0usize;

    for u in units.values().filter(|u| u.side == side) {
        if u.alive {
            alive_total += 1;
            hp_pct_acc += u.hp_pct;
            if u.is_pet {
                sum.alive_pets += 1;
            } else {
                sum.alive_heroes += 1;
                if u.is_any_sealed() {
                    sum.sealed_heroes += 1;
                }
                if u.has_debuff {
                    sum.debuffed_heroes += 1;
                }
                match u.class_id {
                    Some(ClassId::Xuanlei) => sum.magic_dps_count += 1,
                    Some(ClassId::Tianjian) => sum.phys_dps_count += 1,
                    _ => {}
                }
            }
            if u.hp_pct < 0.50 {
                sum.low_hp_allies += 1;
            }
            if u.hp_pct < 0.30 {
                sum.critical_hp_allies += 1;
            }
            if u.has_magic_ward {
                sum.has_magic_ward = true;
            }
            if u.has_phys_ward {
                sum.has_phys_ward = true;
            }
        } else if !u.is_pet {
            sum.dead_heroes += 1;
        }
    }

    if alive_total > 0 {
        sum.avg_hp_pct = hp_pct_acc / alive_total as f32;
    }
    sum
}
