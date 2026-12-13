//! Pre-aim skill targeting preview, floating combat text queuing & cut-in banners.

use std::collections::BTreeMap;

use game_data::{SkillKind, TargetScope};
use shared_proto::{BattleSide, BattleUnitSnapshot, UnitRef};

use crate::vfx_choreo::{PreAimPreview, PreAimTheme};

use super::{
    compute_skill_talent_modifiers, ActiveSkillCutin, BattleClientState, FloatingCombatText,
    FloatingTextKind,
};

impl BattleClientState {
    /// Set or clear the hovered skill ID to render 3D ground reticles, AOE highlights & trajectory arc.
    pub fn set_hovered_skill(&mut self, skill_id: Option<String>) {
        self.hovered_skill_id = skill_id.filter(|s| !s.is_empty());
    }

    /// Resolve live 3D pre-aim target preview (primary + talent-scaled secondary AOE targets + theme).
    pub fn resolve_pre_aim_preview(&self) -> Option<PreAimPreview> {
        if self.is_playing_events() {
            return None;
        }
        let skill_id = self.hovered_skill_id.as_deref()?;
        let snap = self.snapshot.as_ref()?;
        let actor = self.active_command_unit.unwrap_or(self.self_unit_ref);
        let sk_owned = super::pet_skill_lookup::resolve_any_skill_spec(&self.data, skill_id)?;
        let sk = &sk_owned;
        let empty_talents = BTreeMap::new();
        let talents = if actor == self.self_unit_ref {
            &self.talent_ranks
        } else {
            &empty_talents
        };
        let (eff_targets, _, _, _) = compute_skill_talent_modifiers(sk, talents);

        let ally_side = actor.side;
        let enemy_side = match ally_side {
            BattleSide::TeamA => BattleSide::TeamB,
            BattleSide::TeamB => BattleSide::TeamA,
        };

        let theme = match sk.kind {
            SkillKind::Seal | SkillKind::Debuff => PreAimTheme::SealPurpleGold,
            SkillKind::Heal | SkillKind::Cleanse => PreAimTheme::HealJade,
            SkillKind::Revive => PreAimTheme::ReviveGold,
            SkillKind::Buff => PreAimTheme::BuffCyanGold,
            SkillKind::CounterStance | SkillKind::ChargeUp if sk.target == TargetScope::SelfOnly => {
                PreAimTheme::SelfWard
            }
            _ => PreAimTheme::AttackRed,
        };

        let mut primary: Option<UnitRef> = None;
        let mut secondaries: Vec<UnitRef> = Vec::new();
        let max_t = eff_targets.max(1) as usize;

        match sk.target {
            TargetScope::SelfOnly => {
                primary = Some(actor);
            }
            TargetScope::AllyDeadSingle | TargetScope::AllyDeadAll => {
                if let Some(sel) = self.selected_target {
                    if sel.side == ally_side
                        && snap.units.iter().any(|u| u.unit_ref == sel && !u.alive)
                    {
                        primary = Some(sel);
                    }
                }
                if primary.is_none() {
                    primary = snap
                        .units
                        .iter()
                        .find(|u| u.unit_ref.side == ally_side && !u.alive)
                        .map(|u| u.unit_ref);
                }
                if sk.target == TargetScope::AllyDeadAll {
                    for u in snap.units.iter().filter(|u| u.unit_ref.side == ally_side && !u.alive) {
                        if Some(u.unit_ref) != primary {
                            secondaries.push(u.unit_ref);
                        }
                    }
                }
            }
            TargetScope::AllySingle | TargetScope::AllyMulti | TargetScope::AllyAll => {
                let mut allies: Vec<&BattleUnitSnapshot> = snap
                    .units
                    .iter()
                    .filter(|u| u.unit_ref.side == ally_side && u.alive)
                    .collect();
                // Sort lowest HP ratio first for healing/buff targeting intuition
                allies.sort_by(|a, b| {
                    let ra = a.hp as f32 / a.max_hp.max(1) as f32;
                    let rb = b.hp as f32 / b.max_hp.max(1) as f32;
                    ra.total_cmp(&rb).then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
                });
                if let Some(sel) = self.selected_target {
                    if sel.side == ally_side && allies.iter().any(|u| u.unit_ref == sel) {
                        primary = Some(sel);
                    }
                }
                if primary.is_none() {
                    primary = allies.first().map(|u| u.unit_ref);
                }
                let limit = if sk.target == TargetScope::AllyAll { usize::MAX } else { max_t };
                if limit > 1 {
                    for u in allies {
                        if Some(u.unit_ref) != primary && secondaries.len() + 1 < limit {
                            secondaries.push(u.unit_ref);
                        }
                    }
                }
            }
            TargetScope::EnemySingle | TargetScope::EnemyMulti | TargetScope::EnemyAll => {
                let mut enemies: Vec<&BattleUnitSnapshot> = snap
                    .units
                    .iter()
                    .filter(|u| u.unit_ref.side == enemy_side && u.alive)
                    .collect();
                enemies.sort_by_key(|u| u.unit_ref.slot);
                if let Some(sel) = self.selected_target {
                    if sel.side == enemy_side && enemies.iter().any(|u| u.unit_ref == sel) {
                        primary = Some(sel);
                    }
                }
                if primary.is_none() {
                    primary = enemies.first().map(|u| u.unit_ref);
                }
                let limit = if sk.target == TargetScope::EnemyAll { usize::MAX } else { max_t };
                if limit > 1 {
                    for u in enemies {
                        if Some(u.unit_ref) != primary && secondaries.len() + 1 < limit {
                            secondaries.push(u.unit_ref);
                        }
                    }
                }
            }
        }

        Some(PreAimPreview {
            skill_id: skill_id.to_string(),
            actor,
            primary_target: primary,
            secondary_targets: secondaries,
            max_targets: eff_targets.max(1),
            theme,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_floating_text(
        &mut self,
        base_pos: [f32; 3],
        text: String,
        kind: FloatingTextKind,
        combo_index: u8,
        shield_absorbed: u32,
        element_theme: &'static str,
        duration_sec: f32,
    ) {
        self.push_floating_text_for_unit(
            base_pos,
            text,
            kind,
            combo_index,
            shield_absorbed,
            element_theme,
            duration_sec,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_floating_text_for_unit(
        &mut self,
        base_pos: [f32; 3],
        text: String,
        kind: FloatingTextKind,
        combo_index: u8,
        shield_absorbed: u32,
        element_theme: &'static str,
        duration_sec: f32,
        target_unit: Option<UnitRef>,
    ) {
        let id = self.next_float_id;
        self.next_float_id = self.next_float_id.wrapping_add(1).max(1);
        // Deterministic lateral fan spread so simultaneous 10v10 hits fan outward gracefully
        let fan = match id % 5 {
            0 => -0.58,
            1 => 0.56,
            2 => -0.26,
            3 => 0.30,
            _ => 0.04,
        };
        let (vx, vy, vz) = match kind {
            FloatingTextKind::CritDamage => (fan * 0.95, 2.55, fan * 0.35),
            FloatingTextKind::MagicCombo => (fan * 0.85, 2.20, -fan * 0.30),
            FloatingTextKind::ShieldBreak => (fan * 0.72, 2.10, 0.15),
            FloatingTextKind::Damage => (fan * 0.78, 1.85, fan * 0.25),
            FloatingTextKind::Heal | FloatingTextKind::Revive => (fan * 0.22, 1.05, 0.0),
            FloatingTextKind::Status => (fan * 0.28, 0.92, 0.0),
            FloatingTextKind::PvpChargeDelta | FloatingTextKind::MedicineResistance => {
                (fan * 0.36, 1.38, 0.0)
            }
        };
        let jitter_y = ((id % 3) as f32) * 0.14;
        self.floating_texts.push(FloatingCombatText {
            id,
            world_pos: [base_pos[0] + fan * 0.18, base_pos[1] + jitter_y, base_pos[2]],
            velocity: [vx, vy, vz],
            text,
            kind,
            combo_index,
            shield_absorbed,
            element_theme,
            elapsed_sec: 0.0,
            duration_sec,
            target_unit,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn trigger_cutin(
        &mut self,
        title: String,
        actor_name: String,
        subtitle: String,
        school: &str,
        icon_id: String,
        is_artifact: bool,
        hero_asset_id: String,
        grade: Option<String>,
        is_major: bool,
    ) {
        let seq_id = self.next_cutin_seq;
        self.next_cutin_seq = self.next_cutin_seq.wrapping_add(1).max(1);
        self.active_cutin = Some(ActiveSkillCutin {
            seq_id,
            title,
            actor_name,
            subtitle,
            school: school.to_string(),
            icon_id,
            is_artifact,
            hero_asset_id,
            grade,
            is_major,
            elapsed_sec: 0.0,
            duration_sec: if is_artifact {
                0.85
            } else if is_major {
                0.76
            } else {
                0.56
            },
        });
    }

}
