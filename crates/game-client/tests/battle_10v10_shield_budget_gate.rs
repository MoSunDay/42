//! Real Headless-GPU 10v10 Full-Buff 7★甲+ Shield Overexposure & Hero Clarity Gate (TODO #20).

use game_client::battle_scene::BattleClientState;
use game_client::catalog::AssetCatalog;
use game_client::gpu::WgpuRenderer;
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::vfx_choreo::{
    append_persistent_status_auras_with_focus, status_aura_spec, StatusAuraTier,
    ALL_36_STATUS_AURA_KEYS,
};
use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, EquippedAppearanceEntry,
    ServerMsg, StatusEffectView, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

fn build_worst_case_10v10_full_buff_snapshot() -> BattleSnapshot {
    let hero_assets = ["hero_jianxiake", "hero_longtaizi", "hero_feiyannv", "hero_xuanling", "hero_longnv"];
    let pet_assets = ["pet_linghu", "pet_huofeng", "pet_baihu", "pet_qinglong", "pet_qilin"];
    let classes = [ClassId::Tianjian, ClassId::Xuanlei, ClassId::Lingxu, ClassId::Jishi, ClassId::Tianjian];
    let mut units = Vec::with_capacity(20);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for slot in 0..10u8 {
            let is_pet = slot >= 5;
            let idx = (slot % 5) as usize;
            let mut statuses = vec![
                StatusEffectView { key: "opening_barrier".into(), remaining_turns: 3, value: 900 },
                StatusEffectView { key: "phys_dmg_reduce".into(), remaining_turns: 3, value: 30 },
                StatusEffectView { key: "magic_dmg_reduce".into(), remaining_turns: 3, value: 30 },
                StatusEffectView { key: "patk_pdef_up".into(), remaining_turns: 3, value: 20 },
            ];
            if idx == 1 {
                statuses.push(StatusEffectView { key: "seal_magic".into(), remaining_turns: 2, value: 0 });
            } else if idx == 2 {
                statuses.push(StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 350 });
            } else if idx == 3 {
                statuses.push(StatusEffectView { key: "bastion_oath_guard".into(), remaining_turns: 2, value: 0 });
            }
            units.push(BattleUnitSnapshot {
                unit_ref: UnitRef { side, slot },
                name: format!("{:?}-{}", side, slot),
                class_id: (!is_pet).then_some(classes[idx]),
                asset_id: if is_pet { pet_assets[idx] } else { hero_assets[idx] }.into(),
                hp: 4200,
                max_hp: 4200,
                mp: 1200,
                max_mp: 1200,
                rage: 100,
                max_rage: 150,
                shield: 1450,
                alive: true,
                is_pet,
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                statuses,
                medicines_used: 0,
                turn_medicines_taken: 0,
                summons_used: 0,
                formation_pos: FormationPos::default_for_slot(slot),
                party_effect: PartyEffectKind::Balanced,
                appearance: None,
                equipped_appearances: if is_pet {
                    vec![]
                } else {
                    vec![EquippedAppearanceEntry {
                        slot: game_data::EquipSlot::Weapon,
                        appearance_id: "equip_tianjian_s_sword".into(),
                        grade: Grade::Jia,
                        burn_active: true,
                    }]
                },
            });
        }
    }
    BattleSnapshot {
        battle_id: 2020,
        seed: 2020,
        context: BattleContext::PveActivity { activity_id: "star_mansion".into(), stage: 7 },
        turn: 1,
        turn_deadline_secs: 30,
        units,
        encounter_summary: None,
    }
}

#[test]
fn all_36_status_auras_respect_subject_first_luminance_budget() {
    for key in ALL_36_STATUS_AURA_KEYS {
        let spec = status_aura_spec(key).unwrap_or_else(|| panic!("missing status aura for {key}"));
        match spec.tier {
            StatusAuraTier::BodyProtection => assert!(
                spec.intensity <= 0.72,
                "BodyProtection '{key}' intensity {:.2} exceeds 0.72 budget!",
                spec.intensity
            ),
            StatusAuraTier::GroundFoot => assert!(
                spec.intensity <= 0.40,
                "GroundFoot '{key}' intensity {:.2} exceeds 0.40 budget!",
                spec.intensity
            ),
            StatusAuraTier::OverheadControl => assert!(
                spec.intensity <= 0.82,
                "OverheadControl '{key}' intensity {:.2} exceeds 0.82 budget!",
                spec.intensity
            ),
        }
    }
}

#[test]
fn gpu_10v10_full_buff_7star_overexposure_below_3_5pct_and_center_hero_crystal_clear() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("headless HDR wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();

    // 1. Worst-case 10v10 7★甲+ Full-Buff + All-Shield + All-Burn battlefield
    let mut battle = BattleClientState::new(
        data,
        catalog.clone(),
        UnitRef { side: BattleSide::TeamA, slot: 0 },
        ClassId::Tianjian,
    );
    battle.apply_server_msg(ServerMsg::BattleStart(build_worst_case_10v10_full_buff_snapshot()));
    let (cam, draws) = battle.build_25d_battle_draws(1.35);

    let frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 640, 360, &cam, 1.35, [0.05, 0.08, 0.13, 1.0], &draws)
        .expect("render 10v10 full-buff GPU frame");
    let total_px = (frame.width * frame.height) as f32;
    let overexposed = frame
        .rgba
        .chunks_exact(4)
        .filter(|px| px[0] >= 245 && px[1] >= 245 && px[2] >= 245)
        .count();
    let overexposed_pct = (overexposed as f32 / total_px) * 100.0;
    println!(
        "10v10_FULL_BUFF_7STAR_METRICS: overexposed_pct={overexposed_pct:.3}% ({overexposed} px), non_bg_px={}",
        frame.non_bg_pixels
    );
    assert!(
        overexposed_pct < 3.5,
        "10v10 full-buff 7★甲+ overexposed pure-white ratio {overexposed_pct:.2}% exceeded 3.5% budget ({overexposed} px)!"
    );
    assert!(frame.non_bg_pixels > 8000, "20 units must render prominently ({} px)", frame.non_bg_pixels);

    // 2. Center-Zero-Occlusion Fresnel verification: hero WITH shield vs WITHOUT shield
    let close_cam = Camera25D {
        target: Vec3::new(0.0, 0.78, 0.0),
        yaw_deg: 25.0,
        pitch_deg: 18.0,
        distance: 3.1,
        half_height: 1.15,
        ..Camera25D::default()
    };
    let hero_draw = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    let base = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 256, 256, &close_cam, 0.5, [0.05, 0.08, 0.13, 1.0], &[hero_draw.clone()])
        .expect("render bare hero");

    let mut shielded_draws = vec![hero_draw];
    let shielded_unit = build_worst_case_10v10_full_buff_snapshot().units.into_iter().next().unwrap();
    append_persistent_status_auras_with_focus(&shielded_unit, [0.0, 0.0, 0.0], 0.5, true, &mut shielded_draws);
    let shielded = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 256, 256, &close_cam, 0.5, [0.05, 0.08, 0.13, 1.0], &shielded_draws)
        .expect("render shielded hero");

    let mut center_diff_sum = 0.0f32;
    let mut center_cnt = 0.0f32;
    let mut rim_changed_px = 0usize;
    for y in 0..256usize {
        for x in 0..256usize {
            let idx = (y * 256 + x) * 4;
            let d = (base.rgba[idx].abs_diff(shielded.rgba[idx]) as f32
                + base.rgba[idx + 1].abs_diff(shielded.rgba[idx + 1]) as f32
                + base.rgba[idx + 2].abs_diff(shielded.rgba[idx + 2]) as f32)
                / 3.0;
            if (114..142).contains(&x) && (114..142).contains(&y) {
                center_diff_sum += d;
                center_cnt += 1.0;
            } else if d > 8.0 {
                rim_changed_px += 1;
            }
        }
    }
    let center_mean_diff = center_diff_sum / center_cnt.max(1.0);
    println!("SHIELD_CENTER_CLARITY: center_mean_diff={center_mean_diff:.2}/255, rim_changed_px={rim_changed_px}");
    assert!(
        center_mean_diff < 24.0,
        "Shield center occluded hero torso too heavily! center_mean_diff={center_mean_diff:.2}/255"
    );
    assert!(
        rim_changed_px >= 60,
        "Outer Fresnel jade shield rim must remain clearly visible (rim_changed_px={rim_changed_px})"
    );
}
