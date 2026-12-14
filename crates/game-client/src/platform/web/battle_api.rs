//! Battle unit picking, command targeting, camera presets, 3D Skill Dojo preview & SFX drains.

use std::collections::BTreeMap;

use game_data::ClassId;
use shared_proto::{BattleSide, UnitRef};
use wasm_bindgen::prelude::*;
use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::{
    effective_speed_multiplier, BattleClientState, FloatingTextKind,
    PlaybackSpeedPreset,
};
use crate::platform::PlatformTransport;
use crate::render_core::Camera25D;

use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Click directly on any 3D combatant on the diagonal battlefield to select target!
    pub fn pick_battle_unit(&mut self, norm_x: f32, norm_y: f32) -> String {
        if !self.in_battle {
            return "{}".to_string();
        }
        let Some(snap) = &self.battle_state.snapshot else {
            return "{}".to_string();
        };
        let w = self.surface_config.width;
        let h = self.surface_config.height;
        let cam = Camera25D::battle_turn_based();

        let mut best: Option<(f32, UnitRef, String)> = None;
        for u in &snap.units {
            let (pos, _) = self.battle_state.unit_world_pos(u.unit_ref);
            let ys = if u.is_pet { [0.55f32, 1.20f32] } else { [0.95f32, 1.85f32] };
            for cy in ys {
                let center = Vec3::new(pos[0], cy, pos[2]);
                if let Some([pu, pv]) = cam.project_to_norm(center, w, h) {
                    let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
                    if d < 0.088 && best.as_ref().is_none_or(|b| d < b.0) {
                        best = Some((d, u.unit_ref, u.name.clone()));
                    }
                }
            }
        }
        if let Some((_, uref, name)) = best {
            let mut committed = false;
            if self.battle_rail_ui.pending_action.is_some() {
                let mut outbound = Vec::new();
                committed = self.battle_rail_ui.try_commit_picked_target(
                    &mut self.battle_state,
                    uref,
                    &mut outbound,
                );
                if let Some(ref mut tr) = self.transport {
                    for msg in &outbound {
                        let _ = tr.send(msg);
                    }
                }
            } else {
                self.battle_state.selected_target = Some(uref);
            }
            serde_json::json!({
                "selected": true,
                "committed": committed,
                "side": uref.side,
                "slot": uref.slot,
                "name": name,
            })
            .to_string()
        } else {
            serde_json::json!({ "selected": false }).to_string()
        }
    }

    /// Synchronize target selection made via the battle HUD back into the 3D highlight ring.
    pub fn set_battle_target(&mut self, side: &str, slot: u8) {
        let s = match side {
            "TeamA" => BattleSide::TeamA,
            _ => BattleSide::TeamB,
        };
        self.battle_state.selected_target = Some(UnitRef { side: s, slot });
    }

    /// Synchronize which friendly unit is currently being commanded so the 3D spotlight ring tracks it.
    pub fn set_battle_active_unit(&mut self, side: &str, slot: u8) {
        let s = match side {
            "TeamA" => BattleSide::TeamA,
            _ => BattleSide::TeamB,
        };
        self.battle_state.active_command_unit = Some(UnitRef { side: s, slot });
    }

    /// Synchronize the currently hovered skill card into the 3D arena pre-aim ground rings & aiming arc.
    /// Pass `""` to clear the 3D pre-aim overlay.
    pub fn set_hovered_battle_skill(&mut self, skill_id: &str) {
        let opt = if skill_id.is_empty() {
            None
        } else {
            Some(skill_id.to_string())
        };
        self.battle_state.set_hovered_skill(opt);
    }

    /// Configure the battle micro-camera motion preset (`"standard" | "reduced" | "static"`).
    pub fn set_battle_camera_preset(&mut self, preset: &str) {
        use crate::battle_camera::CameraMotionPreset;
        let parsed = match preset {
            "static" | "off" => CameraMotionPreset::Static,
            "reduced" => CameraMotionPreset::Reduced,
            _ => CameraMotionPreset::Standard,
        };
        self.battle_state.set_camera_motion_preset(parsed);
        if let Some(ref mut dojo) = self.dojo_state {
            dojo.set_camera_motion_preset(parsed);
        }
    }

    /// Configure the battle choreography speed preset (`"1.0x" | "1.35x" | "1.75x"`).
    /// PVP battles authoritatively lock effective playback to `1.0x`.
    pub fn set_battle_playback_speed(&mut self, preset: &str) -> String {
        let parsed = match preset {
            "1.35x" | "brisk" => PlaybackSpeedPreset::Brisk135x,
            "1.75x" | "swift" => PlaybackSpeedPreset::Swift175x,
            _ => PlaybackSpeedPreset::Classic1x,
        };
        self.battle_state.set_playback_speed(parsed);
        let is_pvp = self.battle_state.is_pvp_battle();
        let effective = effective_speed_multiplier(parsed, is_pvp);
        let canonical = match parsed {
            PlaybackSpeedPreset::Classic1x => "1.0x",
            PlaybackSpeedPreset::Brisk135x => "1.35x",
            PlaybackSpeedPreset::Swift175x => "1.75x",
        };
        serde_json::json!({
            "preset": canonical,
            "effective": effective,
            "pvp_locked": is_pvp,
        })
        .to_string()
    }

    /// Launch or replay a live 3D Skill Codex & Practice Dojo cast with custom 6-pt talent overrides!
    pub fn preview_skill_in_stage(
        &mut self,
        class_id: &str,
        skill_id: &str,
        talent_ranks_json: &str,
    ) -> Result<String, JsValue> {
        let parsed_cls = match class_id.to_ascii_lowercase().as_str() {
            "lingxu" => ClassId::Lingxu,
            "tianjian" => ClassId::Tianjian,
            "xuanlei" => ClassId::Xuanlei,
            "jishi" => ClassId::Jishi,
            _ => self.battle_state.self_class,
        };
        let talent_ranks: BTreeMap<String, u8> = if talent_ranks_json.trim().is_empty() {
            BTreeMap::new()
        } else {
            serde_json::from_str(talent_ranks_json).unwrap_or_default()
        };
        let (dojo, eff_targets, eff_power, eff_ignore, bonuses) =
            BattleClientState::build_skill_dojo_preview(
                self.game_data.clone(),
                self.catalog.clone(),
                parsed_cls,
                skill_id,
                talent_ranks,
            )
            .map_err(|e| JsValue::from_str(&e))?;
        self.dojo_state = Some(dojo);
        Ok(serde_json::json!({
            "ok": true,
            "skill_id": skill_id,
            "effective_targets": eff_targets,
            "power_pct": eff_power,
            "ignore_def_pct": eff_ignore,
            "talent_bonuses": bonuses,
        })
        .to_string())
    }

    /// Set slow-mo / speed multiplier (`0.25x .. 2.0x`) for the 3D Skill Practice Dojo stage.
    pub fn set_dojo_time_scale(&mut self, scale: f32) {
        self.dojo_speed_scale = scale.clamp(0.25, 2.0);
    }

    /// Exit the 3D Skill Practice Dojo stage cleanly back to world / login viewport.
    pub fn stop_skill_stage_preview(&mut self) {
        self.dojo_state = None;
        self.dojo_speed_scale = 1.0;
    }

    /// Return live Cut-in, parabolic floats, and newly triggered SFX from the active 3D Skill Dojo.
    pub fn take_dojo_overlay_json(&mut self) -> String {
        let Some(ref mut dojo) = self.dojo_state else {
            return serde_json::json!({ "active": false }).to_string();
        };
        let w = self.surface_config.width;
        let h = self.surface_config.height;
        let cam = dojo.camera_rig.apply_to_camera(Camera25D::battle_turn_based());
        let floats_out: Vec<_> = dojo
            .floating_texts
            .iter()
            .filter_map(|ft| {
                let [su, sv] = cam.project_to_norm(
                    Vec3::new(ft.world_pos[0], ft.world_pos[1], ft.world_pos[2]),
                    w,
                    h,
                )?;
                let kind = match ft.kind {
                    FloatingTextKind::Damage => "dmg",
                    FloatingTextKind::CritDamage => "crit",
                    FloatingTextKind::MagicCombo => "combo",
                    FloatingTextKind::ShieldBreak => "shield_break",
                    FloatingTextKind::Heal => "heal",
                    FloatingTextKind::Revive => "revive",
                    FloatingTextKind::Status => "status",
                    FloatingTextKind::PvpChargeDelta => "charge",
                    FloatingTextKind::MedicineResistance => "resist",
                };
                let progress = (ft.elapsed_sec / ft.duration_sec.max(0.1)).clamp(0.0, 1.0);
                Some(serde_json::json!({
                    "id": ft.id,
                    "text": ft.text,
                    "kind": kind,
                    "u": su,
                    "v": sv,
                    "progress": progress,
                    "alpha": (1.0 - progress * progress * progress).clamp(0.0, 1.0),
                    "combo_index": ft.combo_index,
                    "shield_absorbed": ft.shield_absorbed,
                    "element_theme": ft.element_theme,
                }))
            })
            .collect();
        let active_cutin = dojo.active_cutin.as_ref().map(|c| {
            serde_json::json!({
                "seq_id": c.seq_id,
                "title": c.title,
                "actor_name": c.actor_name,
                "subtitle": c.subtitle,
                "school": c.school,
                "icon_id": c.icon_id,
                "is_artifact": c.is_artifact,
                "hero_asset_id": c.hero_asset_id,
                "grade": c.grade,
                "is_major": true,
                "progress": (c.elapsed_sec / c.duration_sec.max(0.05)).clamp(0.0, 1.0),
            })
        });
        let pending_sfx = dojo.drain_pending_sfx();
        serde_json::json!({
            "active": true,
            "playing": dojo.is_playing_events(),
            "banner": dojo.active_playback_banner,
            "active_cutin": active_cutin,
            "floating_texts": floats_out,
            "pending_sfx": pending_sfx,
        })
        .to_string()
    }

    /// Enter deterministic post-battle replay mode driven by `BattleActionDirector`.
    pub fn enter_battle_replay(&mut self) -> bool {
        self.battle_state.enter_replay_mode()
    }

    /// Exit deterministic post-battle replay mode back to settlement view.
    pub fn exit_battle_replay(&mut self) {
        self.battle_state.exit_replay_mode();
    }

    /// Pause or resume active battle replay playback.
    pub fn set_battle_replay_paused(&mut self, paused: bool) {
        self.battle_state.replay_set_paused(paused);
    }

    /// Set replay playback speed multiplier (`0.75x .. 2.0x`).
    pub fn set_battle_replay_speed(&mut self, speed_mult: f32) -> f32 {
        self.battle_state.replay_set_speed(speed_mult)
    }

    /// Deterministically jump battle replay to `turn_idx` (`0`-based).
    pub fn jump_battle_replay_turn(&mut self, turn_idx: u32) -> bool {
        self.battle_state.replay_jump_to_turn(turn_idx as usize)
    }

    /// Step battle replay forward (`+1`) or backward (`-1`) by one semantic action sequence.
    pub fn step_battle_replay_action(&mut self, delta: i32) -> bool {
        self.battle_state.replay_step_action(delta)
    }

    /// Exit the battle viewport back into the 2.5D world after viewing the settlement card.
    pub fn exit_battle_scene(&mut self) {
        self.in_battle = false;
        self.battle_state.settlement = None;
        self.battle_state.snapshot = None;
    }

    /// Drain newly triggered procedural battle SFX IDs for Web Worker synthesis.
    pub fn take_pending_sfx_json(&mut self) -> String {
        let sfx = self.battle_state.drain_pending_sfx();
        serde_json::to_string(&sfx).unwrap_or_else(|_| "[]".to_string())
    }

    /// Drain newly triggered rich combat SFX cues (with BGM sidechain ducking flags) for WebAudio.
    pub fn take_pending_sfx_cues_json(&mut self) -> String {
        let cues = self.battle_state.drain_pending_sfx_cues();
        serde_json::to_string(&cues).unwrap_or_else(|_| "[]".to_string())
    }

    /// Return prioritized battle SFX prewarm manifest (`[{ audio_id, variants, priority }]`)
    /// covering universal hit SFX plus every hero/pet unit skill in the active battle snapshot.
    pub fn battle_prewarm_audio_manifest_json(&self) -> String {
        let manifest = self.battle_state.battle_prewarm_audio_manifest();
        serde_json::to_string(&manifest).unwrap_or_else(|_| "[]".to_string())
    }

    /// Return `{ audio_id: variants }` for all embedded audio blueprints so WebAudio rotates all variants.
    pub fn audio_variants_manifest_json(&self) -> String {
        let map = crate::assets::audio_runtime::build_audio_variants_map(&self.catalog);
        serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string())
    }

    /// Return the desired looping BGM blueprint ID for the active scene (battle vs world map).
    pub fn desired_bgm_id(&self) -> String {
        if self.in_battle {
            return "bgm_guild_war_battle".to_string();
        }
        self.game_data
            .maps
            .maps
            .iter()
            .find(|m| m.id == self.active_map_id)
            .map(|m| m.bgm_asset_id.clone())
            .unwrap_or_else(|| "bgm_changan_city".to_string())
    }

    /// Return the active battle targeting cursor kind for browser CSS SVG cursor styling:
    /// `"default" | "battle_attack" | "battle_skill" | "battle_medicine" | "battle_artifact" | "battle_protect" | "battle_capture"`.
    pub fn desired_cursor_kind(&self) -> String {
        if !self.in_battle || !self.rust_battle_ui_enabled {
            return "default".to_string();
        }
        crate::ui::ui_battle_cursor::battle_cursor_kind_str(
            self.battle_rail_ui.pending_action.as_ref(),
        )
        .to_string()
    }

    /// Drain an interaction that just completed upon walking up to a clicked NPC or Portal.
    pub fn take_arrived_interaction_json(&mut self) -> String {
        match self.arrived_interaction.take() {
            Some(ev) => serde_json::to_string(&ev).unwrap_or_else(|_| "null".to_string()),
            None => "null".to_string(),
        }
    }

}
