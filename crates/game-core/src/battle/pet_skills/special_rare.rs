//! 5 Rare Cross-Build Special Pet Skills + combat reaction hooks:
//! 6. `sp_blade_tempest` (剑雨扫苍穹)     7. `sp_karma_duality` (阴阳判生)
//! 8. `sp_soul_siphon_strike` (噬意破法)  9. `sp_elixir_echo` (青囊济灵)
//! 10. `sp_nirvana_ember` (烬火同归)      + `bastion_oath` / `jade_aegis` hooks

use game_data::{GameData, SkillSpec};
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::status::{apply_or_refresh_status, has_status};

use super::special::has_special_pet_skill;
use super::{is_undying_wraith, PetActiveExtras};

impl BattleEngine {
    /// 6. `sp_blade_tempest` (剑雨扫苍穹): 3-target phys AoE (78%, no combo/no counter); crit applies 2T -10% pdef.
    pub(super) fn exec_sp_blade_tempest(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let targets = self.select_hostile_enemy_targets(actor, requested_target, 3);
        if targets.is_empty() {
            events.push(BattleEvent::ActionSkipped { actor, reason: "target_stealthed".into() });
            return;
        }
        let scale = skill.power_pct / 100.0;
        for tgt in targets {
            let before_len = events.len();
            self.apply_physical_hit(
                data, actor, tgt, scale, 0.0, None, 0, 0, actor_from_stealth, true, events,
            );
            let crit_landed = events[before_len..].iter().any(|ev| {
                matches!(ev, BattleEvent::DamageDealt { target, is_crit: true, .. } if *target == tgt)
            });
            if crit_landed {
                if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
                    if u.alive && !is_undying_wraith(u) {
                        apply_or_refresh_status(&mut u.statuses, "pdef_down", 2, 10);
                        events.push(BattleEvent::StatusApplied {
                            actor, target: tgt, status_key: "pdef_down".into(), turns: 2, resisted: false,
                        });
                    }
                }
            }
        }
    }

    /// 7. `sp_karma_duality` (阴阳判生): 72% Yang (185% phys burst) / 28% Yin (heals target 45% basic atk).
    pub(super) fn exec_sp_karma_duality(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, true) else {
            events.push(BattleEvent::ActionSkipped { actor, reason: "target_stealthed".into() });
            return;
        };
        if self.rng.gen_pct() < 72.0 {
            self.apply_physical_hit(data, actor, target, 1.85, 0.0, None, 0, 0, actor_from_stealth, false, events);
        } else {
            let (patk, pdef) = match (self.units.get(&unit_key(actor)), self.units.get(&unit_key(target))) {
                (Some(a), Some(t)) => (a.effective_patk(), t.effective_pdef()),
                _ => return,
            };
            let heal = (((patk * 1.15 - pdef * 0.55).max(patk * 0.18)) * 0.45).round().max(1.0) as u32;
            if let Some(t) = self.units.get_mut(&unit_key(target)) {
                if t.alive && !is_undying_wraith(t) {
                    let eff_heal = ((heal as f32) * crate::battle::status::anti_heal_multiplier(&t.statuses)).round().max(1.0) as u32;
                    let before = t.hp;
                    t.hp = t.hp.saturating_add(eff_heal).min(t.stats.hp);
                    let actual = t.hp.saturating_sub(before);
                    events.push(BattleEvent::Healed { actor, target, amount: actual });
                }
            }
        }
    }

    /// 8. `sp_soul_siphon_strike` (噬意破法): Adaptive phys/magic 125% single hit + drains 25 rage & 18% current MP.
    pub(super) fn exec_sp_soul_siphon(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let use_magic = self
            .units
            .get(&unit_key(actor))
            .is_some_and(|u| u.effective_matk() > u.effective_patk());
        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, !use_magic) else {
            events.push(BattleEvent::ActionSkipped { actor, reason: "target_stealthed".into() });
            return;
        };
        if use_magic {
            let mut mskill = skill.clone();
            mskill.status_effect = None;
            self.apply_magic_hit(actor, target, &mskill, 1.25, false, false, PetActiveExtras::default(), events);
        } else {
            self.apply_physical_hit(data, actor, target, 1.25, 0.0, None, 0, 0, actor_from_stealth, false, events);
        }
        if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            if tgt.alive {
                let mp_loss = ((tgt.mp as f32) * 0.18).round() as u32;
                let actual_mp = tgt.mp.min(mp_loss);
                tgt.mp = tgt.mp.saturating_sub(actual_mp);
                if actual_mp > 0 {
                    events.push(BattleEvent::MpChanged { target, delta: -(actual_mp as i32) });
                }
                if !tgt.is_pet {
                    let delta = tgt.change_rage(-25);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged { target, delta });
                    }
                }
            }
        }
    }

    /// Hook for `sp_bastion_oath`: consume 1-time `bastion_oath_guard` on protector for -25% intercepted dmg.
    pub(in crate::battle) fn consume_bastion_oath_reduction(&mut self, protector: UnitRef, raw: u32) -> u32 {
        let has_oath = self
            .units
            .get(&unit_key(protector))
            .is_some_and(|u| has_status(&u.statuses, "bastion_oath_guard"));
        if !has_oath {
            return raw;
        }
        if let Some(p) = self.units.get_mut(&unit_key(protector)) {
            p.statuses.retain(|s| s.key != "bastion_oath_guard");
        }
        ((raw as f32) * 0.75).round().max(1.0) as u32
    }

    /// Hook for `sp_jade_aegis`: reflect 30% of absorbed shield damage & apply -10% `enemy_dmg_down` (2T).
    pub(in crate::battle) fn on_jade_aegis_shield_hit(
        &mut self,
        attacker: UnitRef,
        defender: UnitRef,
        shield_absorbed: u32,
        events: &mut Vec<BattleEvent>,
    ) {
        if shield_absorbed == 0 || attacker == defender {
            return;
        }
        let has_aegis = self
            .units
            .get(&unit_key(defender))
            .is_some_and(|u| has_status(&u.statuses, "jade_aegis_reflect"));
        if !has_aegis {
            return;
        }
        let reflect = ((shield_absorbed as f32) * 0.30).round().max(1.0) as u32;
        if let Some(res) = self.apply_unit_damage_from(Some(defender), attacker, reflect, false) {
            events.push(BattleEvent::DamageDealt {
                actor: defender, target: attacker, amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed, is_crit: false, is_magic_combo: false, protected_by: None,
            });
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: attacker });
                self.on_unit_defeated(attacker, events);
            }
        }
        if let Some(a) = self.units.get_mut(&unit_key(attacker)) {
            if a.alive && !is_undying_wraith(a) {
                apply_or_refresh_status(&mut a.statuses, "enemy_dmg_down", 2, 10);
                events.push(BattleEvent::StatusApplied {
                    actor: defender, target: attacker, status_key: "enemy_dmg_down".into(), turns: 2, resisted: false,
                });
            }
        }
    }

    /// Hook for `sp_nirvana_ember` (烬火同归): triggers on true defeat (NOT blessed revive/last stand/wraith).
    pub(in crate::battle) fn trigger_nirvana_ember_on_death(
        &mut self,
        killer: Option<UnitRef>,
        defeated: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (has_ember, max_hp, side) = match self.units.get(&unit_key(defeated)) {
            Some(u) if !u.alive && u.wraith_revive_turns == 0 => {
                (has_special_pet_skill(u, "sp_nirvana_ember"), u.stats.hp, u.unit_ref.side)
            }
            _ => return,
        };
        if !has_ember {
            return;
        }
        if let Some(k) = killer {
            if k.side != side && self.units.get(&unit_key(k)).is_some_and(|u| u.alive) {
                let ember_dmg = ((max_hp as f32) * 0.16).round().max(1.0) as u32;
                if let Some(res) = self.apply_unit_damage_from(Some(defeated), k, ember_dmg, false) {
                    events.push(BattleEvent::DamageDealt {
                        actor: defeated, target: k, amount: res.hp_lost,
                        shield_absorbed: res.shield_absorbed, is_crit: false, is_magic_combo: false, protected_by: None,
                    });
                    if res.defeated {
                        events.push(BattleEvent::UnitDefeated { unit: k });
                        self.on_unit_defeated(k, events);
                    }
                }
            }
        }
        let ally_target = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == side && u.alive && !u.is_pet)
            .min_by_key(|u| ((u.hp as u64 * 10_000) / u.stats.hp.max(1) as u64, u.unit_ref.slot))
            .or_else(|| {
                self.units
                    .values()
                    .filter(|u| u.unit_ref.side == side && u.alive)
                    .min_by_key(|u| ((u.hp as u64 * 10_000) / u.stats.hp.max(1) as u64, u.unit_ref.slot))
            })
            .map(|u| u.unit_ref);
        if let Some(hero_ref) = ally_target {
            if let Some(h) = self.units.get_mut(&unit_key(hero_ref)) {
                if !is_undying_wraith(h) {
                    let heal = ((h.stats.hp as f32) * 0.12 * crate::battle::status::anti_heal_multiplier(&h.statuses)).round().max(1.0) as u32;
                    let before = h.hp;
                    h.hp = h.hp.saturating_add(heal).min(h.stats.hp);
                    let actual = h.hp.saturating_sub(before);
                    if actual > 0 {
                        events.push(BattleEvent::Healed { actor: defeated, target: hero_ref, amount: actual });
                    }
                }
                if !h.is_pet {
                    let delta = h.change_rage(15);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged { target: hero_ref, delta });
                    }
                }
            }
        }
    }
}
