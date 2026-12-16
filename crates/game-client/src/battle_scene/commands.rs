//! Per-unit skill, 10-slot artifact, 4-category medicine, 20-carried / 5-battle-summon pet & turn-command builders.

use std::collections::BTreeMap;

use game_data::{ClassId, PetArchetypeSpec};
use shared_proto::{AutoCombatPreset, BattleUnitSnapshot, ClientMsg, TurnCommand, UnitRef};

use crate::battle_camera::CameraMotionPreset;

use super::{
    compute_skill_talent_modifiers, next_medicine_reduction_pct, ArtifactButtonView,
    BattleClientState, MedicineButtonView, PetSummonButtonView, SkillButtonView,
};

/// Pure rule: alive units and downed revivable characters (`StayCorpse`) may queue turn actions
/// so their chosen skill/artifact/summon/command executes if revived earlier in the same turn.
pub(crate) fn can_unit_queue_action(u: &BattleUnitSnapshot) -> bool {
    u.alive || (!u.is_pet && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse)
}

impl BattleClientState {
    /// Build the 「门派技能」 buttons for the player's main hero.
    pub fn skill_buttons(&self) -> Vec<SkillButtonView> {
        self.skill_buttons_for_unit(self.self_unit_ref)
    }

    /// Resolve a battlefield pet unit snapshot into its canonical `PetArchetypeSpec`.
    pub fn resolve_pet_archetype(&self, u: &BattleUnitSnapshot) -> Option<&PetArchetypeSpec> {
        if !u.is_pet {
            return None;
        }
        if let Some(roster_pet) = self.pet_roster.iter().find(|p| p.name == u.name) {
            if let Some(arch) = self.data.pet(&roster_pet.archetype_id) {
                return Some(arch);
            }
        }
        if let Some(arch) = self.data.pet(&u.asset_id) {
            return Some(arch);
        }
        self.data.pets.archetypes.iter().find(|a| {
            a.asset_id == u.asset_id
                || a.name == u.name
                || u.name.contains(a.name.as_str())
        })
    }

    fn pet_skill_buttons_for_unit(&self, u: &BattleUnitSnapshot) -> Vec<SkillButtonView> {
        let cur_mp = u.mp;
        let alive = u.alive;
        let sealed_magic = u.statuses.iter().any(|s| {
            matches!(
                s.key.as_str(),
                "seal_magic" | "seal_magic_and_shred" | "seal_both" | "chaos"
            )
        });
        let resting = u.statuses.iter().any(|s| s.key == "rest");

        let make_gate = |mp_cost: u32| -> (bool, Option<String>, Option<String>) {
            if !alive {
                (false, Some("灵兽已阵亡".into()), Some("dead".into()))
            } else if resting {
                (false, Some("调息中，本回合休息".into()), Some("resting".into()))
            } else if sealed_magic {
                (false, Some("被封印中，无法释放灵兽技能".into()), Some("sealed".into()))
            } else if cur_mp < mp_cost {
                (false, Some(format!("法力不足（需 {mp_cost} MP）")), Some("no_mp".into()))
            } else {
                (true, None, None)
            }
        };

        // Prefer structured Pet System v2 active skills (4 general active magic pairs + 8 active specials)
        let equipped_v2: Vec<&str> = if let Some(meta) = &u.pet_meta {
            meta.skills.iter().map(String::as_str).collect()
        } else if let Some(rp) = self.pet_roster.iter().find(|p| p.name == u.name) {
            rp.skills.iter().map(String::as_str).collect()
        } else {
            Vec::new()
        };
        let v2_buttons: Vec<SkillButtonView> = equipped_v2
            .into_iter()
            .filter_map(|sid| {
                let entry = self.data.pet_skills.find_skill(sid)?;
                let prof = entry.active?;
                let (enabled, disabled_reason, disabled_kind) = make_gate(prof.mp_cost);
                let tier_prefix = if entry.tier == game_data::PetSkillTier::Special {
                    "【特殊灵技】"
                } else if entry.tier == game_data::PetSkillTier::High {
                    "【高阶灵法】"
                } else {
                    "【灵法】"
                };
                let desc = if prof.cooldown_turns > 0 {
                    format!("{tier_prefix}{}（冷却 {} 回合）", entry.description, prof.cooldown_turns)
                } else {
                    format!("{tier_prefix}{}", entry.description)
                };
                Some(SkillButtonView {
                    skill_id: entry.id.to_string(),
                    name: entry.name.to_string(),
                    class_id: ClassId::Jishi,
                    kind: prof.kind,
                    mp_cost: prof.mp_cost,
                    max_targets: prof.max_targets,
                    base_max_targets: prof.max_targets,
                    hits: prof.hits,
                    power_pct: prof.power_pct.round().max(0.0) as u16,
                    speed_factor_pct: (prof.speed_factor * 100.0).round().max(1.0) as u16,
                    ignore_def_pct: prof.ignore_def_pct.round().max(0.0) as u16,
                    rest_after_use: false,
                    status_effect: prof.status_effect.clone(),
                    status_turns: prof.status_turns,
                    is_talent_unlocked: entry.tier == game_data::PetSkillTier::Special,
                    talent_bonuses: Vec::new(),
                    vfx_asset_id: entry.vfx_asset_id.to_string(),
                    description: desc,
                    target_hint: format!("{:?}", prof.target),
                    enabled,
                    disabled_reason,
                    disabled_kind,
                })
            })
            .collect();
        if !v2_buttons.is_empty() {
            return v2_buttons;
        }

        // Legacy archetype active_skills fallback when no structured v2 skills were attached
        let Some(arch) = self.resolve_pet_archetype(u) else {
            return Vec::new();
        };
        let pet_skills = self.data.pet_skills_for(&arch.id);
        pet_skills
            .iter()
            .map(|ps| {
                let (enabled, disabled_reason, disabled_kind) = make_gate(ps.mp_cost);
                let desc = if ps.cooldown_turns > 0 {
                    format!("{}（冷却 {} 回合）", ps.description, ps.cooldown_turns)
                } else {
                    ps.description.clone()
                };
                SkillButtonView {
                    skill_id: ps.id.clone(),
                    name: ps.name.clone(),
                    class_id: ClassId::Jishi,
                    kind: ps.kind,
                    mp_cost: ps.mp_cost,
                    max_targets: ps.max_targets,
                    base_max_targets: ps.max_targets,
                    hits: ps.hits,
                    power_pct: ps.power_pct.round().max(0.0) as u16,
                    speed_factor_pct: (ps.speed_factor * 100.0).round().max(1.0) as u16,
                    ignore_def_pct: ps.ignore_def_pct.round().max(0.0) as u16,
                    rest_after_use: false,
                    status_effect: ps.status_effect.clone(),
                    status_turns: ps.status_turns,
                    is_talent_unlocked: false,
                    talent_bonuses: Vec::new(),
                    vfx_asset_id: ps.vfx_asset_id.clone(),
                    description: desc,
                    target_hint: format!("{:?}", ps.target),
                    enabled,
                    disabled_reason,
                    disabled_kind,
                }
            })
            .collect()
    }

    /// Build the 「门派技能 / 灵兽主动技」 buttons for ANY controllable friendly unit (hero, companion, or pet).
    pub fn skill_buttons_for_unit(&self, uref: UnitRef) -> Vec<SkillButtonView> {
        let unit_opt = self.unit_snapshot(uref);
        if let Some(u) = unit_opt {
            if u.is_pet {
                return self.pet_skill_buttons_for_unit(u);
            }
        }
        let class_id = unit_opt
            .and_then(|u| u.class_id)
            .unwrap_or(self.self_class);
        let Some(cls) = self.data.class(class_id) else {
            return Vec::new();
        };
        let is_self = uref == self.self_unit_ref;
        let cur_mp = unit_opt.map(|u| u.mp).unwrap_or(0);
        let can_queue = unit_opt.is_some_and(can_unit_queue_action);
        let sealed_magic = unit_opt.is_some_and(|u| {
            u.statuses
                .iter()
                .any(|s| matches!(s.key.as_str(), "seal_magic" | "seal_magic_and_shred" | "seal_both" | "chaos"))
        });
        let resting = unit_opt.is_some_and(|u| u.statuses.iter().any(|s| s.key == "rest"));
        let empty_talents = BTreeMap::new();
        let active_talents = if is_self {
            &self.talent_ranks
        } else {
            &empty_talents
        };

        cls.skills
            .iter()
            .filter(|s| {
                s.required_talent.is_none()
                    || (is_self && self.unlocked_skills.iter().any(|uid| uid == &s.id))
            })
            .map(|sk| {
                let (enabled, disabled_reason, disabled_kind) = if !can_queue {
                    (false, Some("已退场，无法行动".into()), Some("dead".into()))
                } else if resting {
                    (false, Some("调息中，本回合休息".into()), Some("resting".into()))
                } else if sealed_magic {
                    (false, Some("被封印中，无法释放门派技能".into()), Some("sealed".into()))
                } else if cur_mp < sk.mp_cost {
                    (
                        false,
                        Some(format!("法力不足（需 {} MP）", sk.mp_cost)),
                        Some("no_mp".into()),
                    )
                } else {
                    (true, None, None)
                };
                let (eff_targets, eff_power, eff_ignore, talent_bonuses) =
                    compute_skill_talent_modifiers(sk, active_talents);
                SkillButtonView {
                    skill_id: sk.id.clone(),
                    name: sk.name.clone(),
                    class_id,
                    kind: sk.kind,
                    mp_cost: sk.mp_cost,
                    max_targets: eff_targets,
                    base_max_targets: sk.max_targets,
                    hits: sk.hits,
                    power_pct: eff_power,
                    speed_factor_pct: (sk.speed_factor * 100.0).round().max(1.0) as u16,
                    ignore_def_pct: eff_ignore,
                    rest_after_use: sk.rest_after_use,
                    status_effect: sk.status_effect.clone(),
                    status_turns: sk.status_turns,
                    is_talent_unlocked: sk.required_talent.is_some(),
                    talent_bonuses,
                    vfx_asset_id: sk.vfx_asset_id.clone(),
                    description: sk.description.clone(),
                    target_hint: format!("{:?}", sk.target),
                    enabled,
                    disabled_reason,
                    disabled_kind,
                }
            })
            .collect()
    }

    /// Build the 「法器（最多 10 槽）」 dock with live remaining charges, 0-charge disabling, and PVP `-1` animation.
    pub fn artifact_dock_buttons(&self) -> Vec<ArtifactButtonView> {
        let is_pvp = self.is_pvp_battle();
        let self_u = self.self_unit();
        let cur_rage = self_u.map(|u| u.rage).unwrap_or(0);
        let can_queue = self_u.is_some_and(can_unit_queue_action);
        let sealed_art = self_u.is_some_and(|u| u.statuses.iter().any(|s| s.key == "seal_artifact"));

        self.equipped_artifacts
            .iter()
            .enumerate()
            .take(10)
            .map(|(i, inst)| {
                let slot_idx = inst.equipped_slot.unwrap_or(i as u8);
                let spec = self.data.artifact(&inst.artifact_id);
                let name = spec.map(|s| s.name.clone()).unwrap_or_else(|| inst.artifact_id.clone());
                let asset_id = spec
                    .map(|s| s.asset_id.clone())
                    .unwrap_or_else(|| "item_qingxu_vase".to_string());
                let rage_cost = spec.map(|s| s.rage_cost).unwrap_or(50);

                let (enabled, disabled_reason) = if !can_queue {
                    (false, Some("已退场".into()))
                } else if sealed_art {
                    (false, Some("被【禁器玄篆】封禁法器".into()))
                } else if is_pvp && inst.charges == 0 {
                    (false, Some("充能为 0（请用同名法器充能）".into()))
                } else if cur_rage < rage_cost {
                    (false, Some(format!("战意不足（需 {rage_cost} 战意）")))
                } else {
                    (true, None)
                };

                ArtifactButtonView {
                    slot_idx,
                    artifact_id: inst.artifact_id.clone(),
                    name,
                    asset_id,
                    grade: inst.grade,
                    rage_cost,
                    charges: inst.charges,
                    max_charges: inst.max_charges,
                    is_pvp_cost: is_pvp,
                    enabled,
                    disabled_reason,
                    charge_anim: self.artifact_charge_anims.get(&slot_idx).copied(),
                }
            })
            .collect()
    }

    /// Build the 4-category 「战斗药品」 command panel with live per-target resistance warnings (`0/25/50/75/100%`).
    pub fn medicine_buttons(&self, target: Option<UnitRef>) -> Vec<MedicineButtonView> {
        let self_u = self.self_unit();
        let meds_used = self_u.map(|u| u.medicines_used).unwrap_or(0);
        let max_meds = self.data.medicines.max_per_battle;
        let target_u = target.and_then(|t| {
            self.snapshot
                .as_ref()
                .and_then(|s| s.units.iter().find(|u| u.unit_ref == t))
        });
        let target_turn_meds = target_u.map(|u| u.turn_medicines_taken).unwrap_or(0);
        let target_sealed_med = target_u
            .is_some_and(|u| u.statuses.iter().any(|s| s.key == "seal_medicine"));
        let next_red = next_medicine_reduction_pct(target_turn_meds);

        self.medicines
            .iter()
            .map(|stack| {
                let name = self
                    .data
                    .medicines
                    .medicines
                    .iter()
                    .find(|m| m.id == stack.medicine_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| stack.medicine_id.clone());
                let (enabled, disabled_reason) = if stack.count == 0 {
                    (false, Some("库存不足".into()))
                } else if meds_used >= max_meds {
                    (false, Some(format!("单场已达 {max_meds} 次服药上限")))
                } else if target_sealed_med {
                    (false, Some("目标被封药，无法服药".into()))
                } else {
                    (true, None)
                };
                MedicineButtonView {
                    medicine_id: stack.medicine_id.clone(),
                    name,
                    category: stack.category,
                    grade: stack.grade,
                    count: stack.count,
                    next_resistance_pct: next_red,
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Build the up-to-20 carried 「召唤/替换灵兽」 command panel respecting the strict 5-summon battle cap.
    pub fn pet_summon_buttons(&self) -> Vec<PetSummonButtonView> {
        let self_u = self.self_unit();
        let summons_used = self_u.map(|u| u.summons_used).unwrap_or(0);
        let max_summons = self.data.pets.max_battle_summons;
        let can_queue = self_u.is_some_and(can_unit_queue_action);
        let active_front_pet = self.snapshot.as_ref().and_then(|snap| {
            if self.self_unit_ref.slot >= 5 {
                return None;
            }
            let pref = UnitRef {
                side: self.self_unit_ref.side,
                slot: self.self_unit_ref.slot + 5,
            };
            snap.units.iter().find(|u| u.unit_ref == pref && u.alive)
        });
        let mut matched_active = false;

        self.pet_roster
            .iter()
            .map(|p| {
                let slot = p.loadout_slot.unwrap_or(0);
                let asset_id = self
                    .data
                    .pet(&p.archetype_id)
                    .map(|a| a.asset_id.clone())
                    .unwrap_or_else(|| "pet_yunling".into());
                let is_active = if !matched_active {
                    if let Some(fp) = active_front_pet {
                        let hit = fp.name == p.name && fp.max_hp == p.stats.hp;
                        if hit {
                            matched_active = true;
                        }
                        hit
                    } else {
                        false
                    }
                } else {
                    false
                };
                let (enabled, disabled_reason) = if !can_queue {
                    (false, Some("角色已退场，无法召唤".into()))
                } else if is_active {
                    (false, Some("当前已在场出战".into()))
                } else if summons_used >= max_summons {
                    (false, Some(format!("单场已召满 {max_summons} 只召唤兽")))
                } else {
                    (true, None)
                };
                PetSummonButtonView {
                    loadout_slot: slot,
                    pet_id: p.pet_id,
                    archetype_id: p.archetype_id.clone(),
                    name: p.name.clone(),
                    role: p.role,
                    grade: p.grade,
                    aptitude: p.aptitude,
                    hp: p.stats.hp,
                    patk: p.stats.patk,
                    matk: p.stats.matk,
                    spd: p.stats.spd,
                    skills: p.skills.clone(),
                    burn_active: p.burn_active,
                    is_active,
                    asset_id,
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Validate and build `ClientMsg::SubmitTurnCommand` for the active turn.
    pub fn submit_command(
        &mut self,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<ClientMsg, String> {
        let snap = self
            .snapshot
            .as_ref()
            .ok_or_else(|| "Not currently in battle".to_string())?;
        if self.submitted_turn == Some(snap.turn) {
            return Err(format!("Turn {} command already submitted", snap.turn));
        }
        if let TurnCommand::UseArtifact { artifact_slot, .. } = &char_cmd {
            let dock = self.artifact_dock_buttons();
            let btn = dock
                .iter()
                .find(|b| b.slot_idx == *artifact_slot)
                .ok_or_else(|| format!("Artifact slot {artifact_slot} is empty"))?;
            if !btn.enabled {
                return Err(btn
                    .disabled_reason
                    .clone()
                    .unwrap_or_else(|| "Artifact cannot be cast".into()));
            }
        }
        if matches!(char_cmd, TurnCommand::Retreat) && snap.context.is_pvp() {
            return Err("PVP / 帮战对局不可临阵撤退".into());
        }
        if matches!(char_cmd, TurnCommand::Defend | TurnCommand::Protect { .. }) {
            self.defending_units.insert(self.self_unit_ref);
        }
        if matches!(pet_cmd, Some(TurnCommand::Defend | TurnCommand::Protect { .. })) {
            self.defending_units.insert(UnitRef {
                side: self.self_unit_ref.side,
                slot: self.self_unit_ref.slot + 5,
            });
        }
        self.submitted_turn = Some(snap.turn);
        Ok(ClientMsg::SubmitTurnCommand {
            battle_id: snap.battle_id,
            turn: snap.turn,
            char_cmd,
            pet_cmd,
        })
    }

    pub fn set_auto_combat(&mut self, preset: AutoCombatPreset) -> ClientMsg {
        self.auto_preset = preset;
        ClientMsg::SetAutoCombat { preset }
    }

    /// Configure battle camera motion / reduced-motion preset (`Standard` / `Reduced` / `Static`).
    pub fn set_camera_motion_preset(&mut self, preset: CameraMotionPreset) {
        self.camera_rig.preset = preset;
        if preset == CameraMotionPreset::Static {
            self.camera_rig.reset();
            self.hitstop_remaining_sec = 0.0;
            self.unit_hitstops.clear();
            self.unit_squash.clear();
        }
    }
}
