//! 2.5D battlefield draw builder, animation state-machine sync, SFX/VFX helpers & lookup tables.

use game_data::Grade;
use shared_proto::{BattleContext, BattleUnitSnapshot, UnitRef};

use crate::anim_blend::resolve_unit_base_anim;
use crate::render_core::{Camera25D, SceneDrawRequest};
use crate::vfx_choreo::{append_persistent_status_auras_with_focus, append_pre_aim_3d_draws};

use super::{
    diagonal_formation_pos, formation_world_pos, party_effect_visual, ActiveBattleVfx,
    BattleClientState,
};

impl BattleClientState {
    /// Resolve live 2.5D/3D battlefield world position for `uref`, honoring custom `5×3`
    /// `formation_pos` for heroes and strict "宠跟人走" owner-tracking for summon pets!
    pub fn unit_world_pos(&self, uref: UnitRef) -> ([f32; 3], f32) {
        let Some(snap) = &self.snapshot else {
            return diagonal_formation_pos(uref);
        };
        if uref.slot >= 5 {
            let owner_ref = UnitRef {
                side: uref.side,
                slot: uref.slot - 5,
            };
            let pos = snap
                .units
                .iter()
                .find(|u| u.unit_ref == owner_ref)
                .or_else(|| snap.units.iter().find(|u| u.unit_ref == uref))
                .map(|u| u.formation_pos)
                .unwrap_or_else(|| game_data::FormationPos::default_for_slot(uref.slot));
            formation_world_pos(uref.side, pos, true)
        } else {
            let pos = snap
                .units
                .iter()
                .find(|u| u.unit_ref == uref)
                .map(|u| u.formation_pos)
                .unwrap_or_else(|| game_data::FormationPos::default_for_slot(uref.slot));
            formation_world_pos(uref.side, pos, false)
        }
    }
    pub(super) fn spawn_vfx(&mut self, vfx_asset_id: &str, world_pos: [f32; 3], duration_sec: f32, scale: f32) {
        if self.catalog.has_visual(vfx_asset_id) {
            self.vfx_history.push(vfx_asset_id.to_string());
            self.active_vfx.push(ActiveBattleVfx {
                vfx_asset_id: vfx_asset_id.to_string(),
                world_pos,
                elapsed_sec: 0.0,
                duration_sec,
                scale,
            });
        }
    }

    pub(super) fn push_sfx(&mut self, sfx_id: &str) {
        self.push_sfx_with_duck(sfx_id, false, 1.0);
    }

    pub(super) fn push_sfx_with_duck(&mut self, sfx_id: &str, duck_bgm: bool, gain: f32) {
        if self.catalog.has_audio(sfx_id) {
            self.pending_sfx.push(sfx_id.to_string());
            self.pending_sfx_cues
                .push(crate::assets::audio_runtime::BattleSfxCue::with_duck(
                    sfx_id, duck_bgm, gain,
                ));
            self.sfx_history.push(sfx_id.to_string());
        }
    }

    /// Resolve the active `(anim_name, anim_time)` for a battlefield unit from transient overrides
    /// or persistent combat states (`dead`, `victory`, `sealed`, `guard`, `weak_idle`, `idle`).
    pub fn desired_unit_anim(&self, unit: &BattleUnitSnapshot, time_sec: f32) -> (String, f32) {
        if let Some(ov) = self.unit_overrides.get(&unit.unit_ref) {
            let (name, t) = ov.effective_anim_and_time();
            return (name.to_string(), t);
        }
        let winner = self.settlement.as_ref().and_then(|s| s.winner);
        let is_defending = self.defending_units.contains(&unit.unit_ref);
        let base_clock = self.unit_local_clocks.get(&unit.unit_ref).copied().unwrap_or(time_sec);
        let loop_time = base_clock + (unit.unit_ref.slot as f32) * 0.19;
        resolve_unit_base_anim(unit, winner, is_defending, loop_time, self.victory_elapsed_sec)
    }

    pub(super) fn sync_unit_anim_state_machines(&mut self, dt_sec: f32) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        let clock = self.battle_clock_sec;
        let updates: Vec<(UnitRef, String, f32)> = snap
            .units
            .iter()
            .map(|u| {
                let (anim, t) = self.desired_unit_anim(u, clock);
                (u.unit_ref, anim, t)
            })
            .collect();
        for (uref, anim, t) in updates {
            let u_dt = self.unit_hitstops.unit_dt(uref, dt_sec);
            self.unit_anim_sm.entry(uref).or_default().update(&anim, t, u_dt);
        }
    }

    /// Drain newly triggered SFX IDs to pass into `ProceduralAudioEngine` / Web Worker.
    pub fn drain_pending_sfx(&mut self) -> Vec<String> {
        self.pending_sfx_cues.clear();
        std::mem::take(&mut self.pending_sfx)
    }

    /// Drain newly triggered rich combat SFX cues (carrying BGM sidechain ducking flags).
    pub fn drain_pending_sfx_cues(&mut self) -> Vec<crate::assets::audio_runtime::BattleSfxCue> {
        self.pending_sfx.clear();
        std::mem::take(&mut self.pending_sfx_cues)
    }

    /// Collect prioritized battle SFX prewarm manifest for all units in the current battle snapshot.
    pub fn battle_prewarm_audio_manifest(
        &self,
    ) -> Vec<crate::assets::audio_runtime::AudioPrewarmEntry> {
        crate::assets::audio_runtime::collect_battle_prewarm_manifest(
            self.snapshot.as_ref(),
            &self.data,
            &self.catalog,
        )
    }

    /// Build 2.5D GPU draw requests for the diagonal 5v5 / 10v10 battlefield + live procedural VFX!
    pub fn build_25d_battle_draws(&self, time_sec: f32) -> (Camera25D, Vec<SceneDrawRequest>) {
        let mut draws = Vec::new();

        // Arena backdrop landmark
        let mut banner = SceneDrawRequest::new("scene_guild_banner", [0.0, 0.0, -4.4]);
        banner.scale = 1.45;
        banner.grade_highlight = Some(Grade::Jia);
        draws.push(banner);

        // 45-degree MengHuan/ShenWu opposing formation floor arrays (celadon-gold vs crimson-gold)
        append_formation_floor_arrays(time_sec, &mut draws);

        let acting_play_unit = self.active_playback_telemetry().0;

        if let Some(snap) = &self.snapshot {
            for u in &snap.units {
                let (mut pos, mut yaw) = self.unit_world_pos(u.unit_ref);
                if let Some(ov) = self.unit_overrides.get(&u.unit_ref) {
                    for i in 0..3 { pos[i] += ov.world_offset[i]; }
                    yaw += ov.yaw_offset_deg;
                }
                let vibe = self.unit_hitstops.vibration_offset(u.unit_ref);
                pos[0] += vibe[0];
                pos[2] += vibe[2];
                let (anim, anim_time) = self.desired_unit_anim(u, time_sec);
                let anim_blend = self
                    .unit_anim_sm
                    .get(&u.unit_ref)
                    .and_then(|sm| sm.active_blend(&anim));
                let base_asset = if self.catalog.has_visual(&u.asset_id) {
                    u.asset_id.as_str()
                } else if u.is_pet && self.catalog.has_visual("pet_paopao") {
                    "pet_paopao"
                } else {
                    "hero_jianxiake"
                };
                let asset = if !u.is_pet
                    && (!u.equipped_appearances.is_empty() || u.appearance.is_some())
                {
                    crate::paperdoll_cache::paperdoll_asset_key_with_appearance(
                        base_asset,
                        u.appearance.as_ref(),
                        &u.equipped_appearances,
                    )
                } else {
                    base_asset.to_string()
                };
                let mut req = SceneDrawRequest::new(asset, pos);
                req.yaw_deg = yaw;
                req.scale = if u.is_pet { 0.86 } else { 1.04 };
                req.scale_xyz = self.unit_squash.scale_for(u.unit_ref);
                req.anim_name = Some(anim);
                req.time_sec = anim_time;
                req.anim_blend = anim_blend;
                let pet_burn_active = u.pet_meta.as_ref().is_some_and(|m| m.burn_active);
                let equip_burn_active = !u.is_pet && u.equipped_appearances.iter().any(|a| a.burn_active);
                let any_burn_active = pet_burn_active || equip_burn_active;
                req.potential_ignited = u.alive && (u.rage >= 100 || any_burn_active);
                if let Some(flash) = self.unit_hit_flashes.get(&u.unit_ref) {
                    req.dye_tint = flash.to_flash_dye_tint();
                } else if u.alive && u.statuses.iter().any(|s| s.key == "stealth") {
                    // True 38% translucent stealth phantom body + eerie blue Fresnel rim (zero golden lotus!)
                    req.dye_tint = [0.34, 0.76, 1.0, -0.38];
                    req.cast_shadow = false;
                }
                if (Some(u.unit_ref) == self.active_command_unit && !self.is_playing_events())
                    || Some(u.unit_ref) == self.selected_target
                {
                    req.grade_highlight = Some(Grade::Jia);
                } else if u.unit_ref == self.self_unit_ref {
                    req.grade_highlight = Some(Grade::Yi);
                }
                draws.push(req);
                // Rotating golden foot ring under currently commanded or acting unit
                let is_focus = (Some(u.unit_ref) == self.active_command_unit && !self.is_playing_events())
                    || Some(u.unit_ref) == acting_play_unit;
                if u.alive && is_focus {
                    append_unit_foot_ring(
                        pos,
                        "__vfx_fx__:circle:bagua",
                        [1.0, 0.84, 0.32],
                        [1.0, 0.96, 0.72],
                        0.92,
                        time_sec * 48.0,
                        0.82,
                        &mut draws,
                    );
                } else if u.alive
                    && Some(u.unit_ref) == self.selected_target
                    && !self.is_playing_events()
                {
                    let is_ally = u.unit_ref.side == self.self_unit_ref.side;
                    let (pcol, scol, mesh) = if is_ally {
                        ([0.22, 0.94, 0.66], [0.85, 1.0, 0.88], "__vfx_fx__:circle:lotus")
                    } else {
                        ([1.0, 0.30, 0.26], [1.0, 0.84, 0.42], "__vfx_fx__:circle:sword")
                    };
                    append_unit_foot_ring(pos, mesh, pcol, scol, 0.98, -time_sec * 56.0, 0.78, &mut draws);
                } else if u.alive && any_burn_active {
                    let is_focus = Some(u.unit_ref) == acting_play_unit
                        || Some(u.unit_ref) == self.active_command_unit
                        || Some(u.unit_ref) == self.selected_target;
                    append_unit_foot_ring(
                        pos,
                        "__vfx_fx__:circle:lotus",
                        [0.92, 0.34, 0.14],
                        [0.96, 0.76, 0.32],
                        0.74,
                        time_sec * 34.0,
                        if is_focus { 0.48 } else { 0.24 },
                        &mut draws,
                    );
                } else if u.alive && !u.is_pet {
                    if let Some((_, _, pcol, scol)) = party_effect_visual(u.party_effect) {
                        append_unit_foot_ring(
                            pos,
                            "__vfx_fx__:circle:bagua",
                            pcol,
                            scol,
                            0.68,
                            time_sec * 18.0,
                            0.20,
                            &mut draws,
                        );
                    }
                }
                // Subject-first governed 3D status auras: quiet at idle, luminous focus lift on caster/target!
                let is_focus_unit = Some(u.unit_ref) == acting_play_unit
                    || Some(u.unit_ref) == self.active_command_unit
                    || Some(u.unit_ref) == self.selected_target;
                append_persistent_status_auras_with_focus(u, pos, time_sec, is_focus_unit, &mut draws);
            }
        }

        // 3D Target Pre-Aim ground circles (primary + AOE secondary highlights) & marching aiming arc!
        if let Some(preview) = self.resolve_pre_aim_preview() {
            let (actor_pos, _) = self.unit_world_pos(preview.actor);
            let primary_pos = preview.primary_target.map(|t| self.unit_world_pos(t).0);
            let sec_positions: Vec<[f32; 3]> = preview
                .secondary_targets
                .iter()
                .map(|&t| self.unit_world_pos(t).0)
                .collect();
            append_pre_aim_3d_draws(
                &preview,
                actor_pos,
                primary_pos,
                &sec_positions,
                time_sec,
                &mut draws,
            );
        }

        // Render floating 3D tactical artifact manifestations (all 24 artifacts summon their real model!)
        for manifest in &self.active_artifact_manifestations {
            manifest.append_draws(&self.catalog, &mut draws);
        }

        // Overlay active procedural `xianforge` battle VFX & 4-stage choreographed VFX
        for vfx in &self.active_vfx {
            let mut req = SceneDrawRequest::new(&vfx.vfx_asset_id, vfx.world_pos);
            req.anim_name = Some("play".into());
            req.time_sec = vfx.elapsed_sec;
            req.scale = vfx.scale;
            req.cast_shadow = false;
            req.vfx_progress = (vfx.elapsed_sec / vfx.duration_sec.max(0.05)).clamp(0.002, 1.0);
            draws.push(req);
        }
        self.choreographer.append_draws(&self.catalog, &mut draws);
        self.weapon_trails.append_draws(&mut draws);
        let cam = self.camera_rig.apply_to_camera(Camera25D::battle_turn_based());
        let (view, _) = cam.view_and_proj(1280, 720);
        let cam_r = xianforge_core::core::math3d::Vec3::new(view.m[0][0], view.m[0][1], view.m[0][2]);
        let cam_u = xianforge_core::core::math3d::Vec3::new(view.m[1][0], view.m[1][1], view.m[1][2]);
        self.particle_pool.append_draw(cam_r, cam_u, &mut draws);
        self.impact_fx.append_draws(&mut draws);
        (cam, draws)
    }

}

pub(super) fn battle_context_label(ctx: &BattleContext) -> String {
    match ctx {
        BattleContext::PvpWild { map_id } => format!("野外 PVP · {map_id}"),
        BattleContext::GuildWar { war_epoch, map_id } => {
            format!("第 {war_epoch} 期帮派领地战 · {map_id}")
        }
        BattleContext::PveActivity { activity_id, stage } => {
            format!("PVE 玩法 · {activity_id} 第 {stage} 关")
        }
        BattleContext::PetRealm { map_id, .. } => format!("灵兽秘境 · {map_id}"),
    }
}

fn append_formation_floor_arrays(time_sec: f32, out: &mut Vec<SceneDrawRequest>) {
    // Ally bottom-right 45-degree formation rune array (celadon jade + gilded gold)
    append_unit_foot_ring(
        [2.85, 0.015, 2.40],
        "__vfx_fx__:circle:bagua",
        [0.06, 0.24, 0.20],
        [0.24, 0.20, 0.09],
        2.05,
        time_sec * 4.0,
        0.18,
        out,
    );
    // Enemy top-left 45-degree formation rune array (ultra-subtle crimson + bronze)
    append_unit_foot_ring(
        [-2.85, 0.015, -2.40],
        "__vfx_fx__:circle:bagua",
        [0.24, 0.08, 0.07],
        [0.24, 0.17, 0.07],
        2.05,
        -time_sec * 4.0,
        0.18,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_unit_foot_ring(
    pos: [f32; 3],
    mesh: &str,
    primary_col: [f32; 3],
    secondary_col: [f32; 3],
    scale: f32,
    yaw_deg: f32,
    intensity: f32,
    out: &mut Vec<SceneDrawRequest>,
) {
    let mut ring = SceneDrawRequest::new(mesh, [pos[0], pos[1].max(0.015), pos[2]]);
    ring.yaw_deg = yaw_deg % 360.0;
    ring.scale = scale;
    ring.anim_name = None;
    ring.cast_shadow = false;
    ring.vfx_progress = 0.0;
    ring.vfx_intensity = intensity;
    ring.dye_tint = [primary_col[0], primary_col[1], primary_col[2], intensity];
    ring.vfx_secondary_color = [secondary_col[0], secondary_col[1], secondary_col[2], 1.0];
    out.push(ring);
}

pub(super) fn artifact_to_vfx(artifact_id: &str) -> &'static str {
    match artifact_id {
        "art_taiqing_vase" | "art_suxue_cup" => "vfx_jishi_lotus_cleanse",
        "art_ganlin_chalice" | "art_qingdi_lotus" => "vfx_heal_aura",
        "art_guixu_gourd" | "art_fanhun_talisman" => "vfx_revive_lotus",
        "art_liangyi_mirror" => "vfx_jishi_shield_heal",
        "art_xuanhuang_bell" | "art_xuanjia_shield" | "art_zhoutian_banner" => "vfx_jishi_phys_ward",
        "art_pojun_sword" => "vfx_triple_slash",
        "art_guanri_cone" => "vfx_tianjian_pierce_star",
        "art_lihuo_lamp" => "vfx_fire_lotus",
        "art_chixiao_banner" => "vfx_xuanlei_karma_flame",
        "art_suohun_bell" => "vfx_xuanlei_mana_drain",
        "art_hanyu_pendant" => "vfx_lingxu_chengxin",
        "art_songfeng_fan" => "vfx_jishi_lotus_cleanse",
        "art_jinglei_drum" => "vfx_lingxu_taiyi",
        "art_chengfeng_seal" | "art_fuyao_flag" => "vfx_passive_lingxu",
        "art_xuanshuang_seal" => "vfx_ice_freeze",
        "art_cangqiong_drum" => "vfx_jishi_panshi",
        "art_zhenyue_seal" => "vfx_tianjian_antiheal",
        "art_suiyue_hammer" => "vfx_lingxu_shigu",
        _ => "vfx_buff_atk_def",
    }
}

pub(super) fn status_to_vfx(status_key: &str) -> &'static str {
    match status_key {
        "seal_magic" | "seal_magic_and_shred" | "seal_artifact" | "seal_medicine" => {
            "vfx_seal_talisman"
        }
        "seal_both" => "vfx_ice_freeze",
        "chaos" => "vfx_soul_maze",
        "burn" => "vfx_buff_burn",
        "anti_heal" | "def_down_major" | "pdef_down" | "mdef_down" => "vfx_buff_antiheal",
        "shield" | "phys_immune" | "magic_dmg_reduce" | "phys_dmg_reduce" | "counter_stance" => {
            "vfx_buff_shield"
        }
        _ => "vfx_buff_atk_def",
    }
}

/// Single-source-of-truth VFX -> Impact SFX delegation (shared with `xianforge-studio`).
pub(crate) fn vfx_to_sfx(vfx_id: &str) -> &'static str {
    xianforge_core::audio::resolve_vfx_sfx(vfx_id)
}
