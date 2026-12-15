//! Interactive 3D Skill Dojo preview battle state generator.

use std::collections::BTreeMap;

use game_data::{ClassId, FormationPos, GameData, PartyEffectKind, SkillKind, TargetScope};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};

use crate::catalog::AssetCatalog;
use super::{compute_skill_talent_modifiers, BattleClientState};

impl BattleClientState {
    /// Preview a skill (with live 6-pt talent overrides!) onto 5 training dummies / allies with full 4-stage VFX,
    /// Cut-in banner, micro-camera punch, hit-flash, parabolic floats, and beat-synced SFX!
    pub fn build_skill_dojo_preview(
        data: GameData,
        catalog: AssetCatalog,
        class_id: ClassId,
        skill_id: &str,
        talent_ranks: BTreeMap<String, u8>,
    ) -> Result<(Self, u8, u16, u16, Vec<String>), String> {
        let cls = data
            .class(class_id)
            .ok_or_else(|| format!("Unknown class {class_id:?}"))?;
        let sk = data
            .skill(skill_id)
            .ok_or_else(|| format!("Unknown skill '{skill_id}'"))?
            .clone();
        let (eff_targets, eff_power, eff_ignore, bonuses) =
            compute_skill_talent_modifiers(&sk, &talent_ranks);

        let hero_ref = UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        };
        let mut units = vec![
            BattleUnitSnapshot {
                unit_ref: hero_ref,
                name: format!("{}·演武修士", cls.name),
                class_id: Some(class_id),
                is_pet: false,
                asset_id: cls.hero_asset_id.clone(),
                hp: 2600,
                max_hp: 2600,
                mp: 1800,
                max_mp: 1800,
                rage: 120,
                max_rage: 150,
                shield: 0,
                alive: true,
                summons_used: 0,
                medicines_used: 0,
                turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: FormationPos::default_for_slot(0),
                party_effect: PartyEffectKind::Balanced,
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None,
                death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                linked_group: None,
                role_tag: None,
            },
            BattleUnitSnapshot {
                unit_ref: UnitRef {
                    side: BattleSide::TeamA,
                    slot: 1,
                },
                name: "同门木偶·重伤".into(),
                class_id: Some(ClassId::Tianjian),
                is_pet: false,
                asset_id: "hero_jianxiake".into(),
                hp: if sk.target == TargetScope::AllyDeadSingle { 0 } else { 1200 },
                max_hp: 2400,
                mp: 900,
                max_mp: 1200,
                rage: 40,
                max_rage: 150,
                shield: 0,
                alive: sk.target != TargetScope::AllyDeadSingle,
                summons_used: 0,
                medicines_used: 0,
                turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: FormationPos::default_for_slot(1),
                party_effect: PartyEffectKind::Balanced,
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None,
                death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                linked_group: None,
                role_tag: None,
            },
        ];
        for slot in 2..5u8 {
            units.push(BattleUnitSnapshot {
                unit_ref: UnitRef {
                    side: BattleSide::TeamA,
                    slot,
                },
                name: format!("演武同门{}", slot),
                class_id: Some(if slot % 2 == 0 { ClassId::Jishi } else { ClassId::Tianjian }),
                is_pet: false,
                asset_id: if slot % 2 == 0 {
                    "hero_lingxugong".into()
                } else {
                    "hero_xuancaie".into()
                },
                hp: 1500,
                max_hp: 2400,
                mp: 900,
                max_mp: 1200,
                rage: 50,
                max_rage: 150,
                shield: 0,
                alive: true,
                summons_used: 0,
                medicines_used: 0,
                turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: FormationPos::default_for_slot(slot),
                party_effect: PartyEffectKind::Balanced,
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None,
                death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                linked_group: None,
                role_tag: None,
            });
        }
        for slot in 0..5u8 {
            units.push(BattleUnitSnapshot {
                unit_ref: UnitRef {
                    side: BattleSide::TeamB,
                    slot,
                },
                name: format!("演武玄木偶·{}", slot + 1),
                class_id: Some(ClassId::Xuanlei),
                is_pet: false,
                asset_id: if slot % 2 == 0 {
                    "mob_yaohu".into()
                } else {
                    "hero_longtaizi".into()
                },
                hp: 2400,
                max_hp: 2400,
                mp: 1000,
                max_mp: 1000,
                rage: 40,
                max_rage: 150,
                shield: if slot == 0 && sk.id == "xuanlei_shield_breaker" { 360 } else { 0 },
                alive: true,
                summons_used: 0,
                medicines_used: 0,
                turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: FormationPos::default_for_slot(slot),
                party_effect: PartyEffectKind::Balanced,
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None,
                death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                linked_group: None,
                role_tag: None,
            });
        }

        let snap = BattleSnapshot {
            battle_id: 990_000,
            context: BattleContext::PveActivity {
                activity_id: "skill_dojo_preview".into(),
                stage: 1,
            },
            turn: 1,
            turn_deadline_secs: 99,
            seed: 42,
            units,
                    encounter_summary: None,
        };

        let mut events = vec![BattleEvent::SkillCast {
            actor: hero_ref,
            skill_id: sk.id.clone(),
            mp_spent: sk.mp_cost,
        }];
        let t_count = eff_targets.clamp(1, 5);
        let hits = sk.hits.max(1);
        let base_amt = ((eff_power.max(60) as u32) * 4) / (hits as u32).max(1);

        match sk.kind {
            SkillKind::PhysicalAttack | SkillKind::MagicAttack => {
                for idx in 0..t_count {
                    let tgt = UnitRef {
                        side: BattleSide::TeamB,
                        slot: idx,
                    };
                    for h in 0..hits {
                        let is_crit = (idx == 0 && h + 1 == hits) || (hits >= 3 && h == 2);
                        let amt = if is_crit { (base_amt * 15) / 10 } else { base_amt + (h as u32) * 65 };
                        let shield_abs = if idx == 0 && sk.id == "xuanlei_shield_breaker" && h == 0 {
                            360
                        } else {
                            0
                        };
                        events.push(BattleEvent::DamageDealt {
                            actor: hero_ref,
                            target: tgt,
                            amount: amt,
                            shield_absorbed: shield_abs,
                            is_crit,
                            is_magic_combo: false,
                            protected_by: None,
                        });
                    }
                    if let Some(ref st) = sk.status_effect {
                        if sk.status_turns > 0 && st != "rest" {
                            events.push(BattleEvent::StatusApplied {
                                actor: hero_ref,
                                target: tgt,
                                status_key: st.clone(),
                                turns: sk.status_turns,
                                resisted: false,
                            });
                        }
                    }
                }
            }
            SkillKind::Seal | SkillKind::Debuff => {
                let st_key = sk
                    .status_effect
                    .clone()
                    .unwrap_or_else(|| "seal_magic".to_string());
                for idx in 0..t_count {
                    events.push(BattleEvent::StatusApplied {
                        actor: hero_ref,
                        target: UnitRef {
                            side: BattleSide::TeamB,
                            slot: idx,
                        },
                        status_key: st_key.clone(),
                        turns: sk.status_turns.max(2),
                        resisted: false,
                    });
                }
            }
            SkillKind::Heal => {
                for idx in 0..t_count {
                    let tgt = UnitRef {
                        side: BattleSide::TeamA,
                        slot: idx,
                    };
                    events.push(BattleEvent::Healed {
                        actor: hero_ref,
                        target: tgt,
                        amount: base_amt.max(420),
                    });
                    if let Some(ref st) = sk.status_effect {
                        if sk.status_turns > 0 {
                            events.push(BattleEvent::StatusApplied {
                                actor: hero_ref,
                                target: tgt,
                                status_key: st.clone(),
                                turns: sk.status_turns,
                                resisted: false,
                            });
                        }
                    }
                }
            }
            SkillKind::Revive => {
                events.push(BattleEvent::Revived {
                    actor: hero_ref,
                    target: UnitRef {
                        side: BattleSide::TeamA,
                        slot: 1,
                    },
                    hp_restored: base_amt.max(760),
                });
            }
            SkillKind::Cleanse => {
                for idx in 0..t_count {
                    let tgt = UnitRef {
                        side: BattleSide::TeamA,
                        slot: idx,
                    };
                    events.push(BattleEvent::StatusCleansed {
                        actor: hero_ref,
                        target: tgt,
                        removed_keys: vec!["seal_magic".into()],
                    });
                    if sk.power_pct > 0.0 {
                        events.push(BattleEvent::Healed {
                            actor: hero_ref,
                            target: tgt,
                            amount: base_amt.max(240),
                        });
                    }
                }
            }
            SkillKind::Buff | SkillKind::ChargeUp | SkillKind::CounterStance => {
                let st_key = sk
                    .status_effect
                    .clone()
                    .unwrap_or_else(|| "patk_pdef_up".to_string());
                let count = if sk.target == TargetScope::SelfOnly { 1 } else { t_count };
                for idx in 0..count {
                    events.push(BattleEvent::StatusApplied {
                        actor: hero_ref,
                        target: UnitRef {
                            side: BattleSide::TeamA,
                            slot: idx,
                        },
                        status_key: st_key.clone(),
                        turns: sk.status_turns.max(2),
                        resisted: false,
                    });
                }
            }
        }

        let mut dojo = Self::new(data, catalog, hero_ref, class_id);
        dojo.talent_ranks = talent_ranks;
        dojo.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
        dojo.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 990_000,
            turn: 1,
            events,
            snapshot: snap,
        });
        // Prime first frame so Cut-in + Anticipation VFX are immediately active on return
        dojo.tick(0.016);
        Ok((dojo, eff_targets, eff_power, eff_ignore, bonuses))
    }
}

