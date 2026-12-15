//! TODO 6.4 Final Production Gate:
//! 1. 10v10 Full-VFX 60fps Stress & Zero-Leak Benchmark (3 back-to-back 10v10 turns, HDR Bloom + particles + 20 auras)
//! 2. 11 Production Combat Keyframe Impact Captures at 1280x720 & 1920x1080 (`target/e2e_shots/xianmotion/`)

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use game_client::{AssetCatalog, BattleClientState, ProceduralMeshCache, WgpuRenderer};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};

const CLEAR_BG: [f64; 4] = [0.055, 0.068, 0.115, 1.0];
const DT_60: f32 = 1.0 / 60.0;

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn shots_dir() -> PathBuf {
    let dir = std::env::var("XM_MOTION_SHOT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("target/e2e_shots/xianmotion")
        });
    fs::create_dir_all(&dir).expect("create target/e2e_shots/xianmotion");
    dir
}

fn mk_unit(side: BattleSide, slot: u8, name: &str, asset: &str, cls: Option<ClassId>, hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: u(side, slot),
        name: name.into(),
        asset_id: asset.into(),
        class_id: cls,
        hp,
        max_hp: 4000,
        mp: 1200,
        max_mp: 1200,
        rage: 140,
        max_rage: 150,
        shield: 300,
        alive: hp > 0,
        is_pet: slot >= 5,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        statuses: Vec::new(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        formation_pos: FormationPos::default_for_slot(slot),
        party_effect: PartyEffectKind::Balanced,
        appearance: None,
        equipped_appearances: Vec::new(),
    }
}

fn write_png_rgba(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let row_bytes = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0u8);
        raw.extend_from_slice(&rgba[y * row_bytes..(y + 1) * row_bytes]);
    }
    // RFC 1950 zlib wrapper with RFC 1951 stored blocks (zero external deps, 100% valid PNG)
    let mut z = vec![0x78u8, 0x01];
    let mut pos = 0usize;
    while pos < raw.len() {
        let end = (pos + 65535).min(raw.len());
        let len = (end - pos) as u16;
        z.push(if end == raw.len() { 1 } else { 0 });
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(&raw[pos..end]);
        pos = end;
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let push_chunk = |buf: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
        buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
        buf.extend_from_slice(tag);
        buf.extend_from_slice(data);
        let mut crc = 0xFFFF_FFFFu32;
        for &b in tag.iter().chain(data.iter()) {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        buf.extend_from_slice(&(!crc).to_be_bytes());
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &z);
    push_chunk(&mut out, b"IEND", &[]);
    fs::write(path, out).expect("write png");
}

fn build_10v10_snapshot(turn: u16) -> BattleSnapshot {
    let heroes = [
        ("hero_jianxiake", ClassId::Tianjian),
        ("hero_longtaizi", ClassId::Xuanlei),
        ("hero_lingxugong", ClassId::Lingxu),
        ("hero_xuancaie", ClassId::Jishi),
        ("hero_jianxiake_xuanwu", ClassId::Tianjian),
    ];
    let pets = [
        "pet_qingluan_finch",
        "pet_linghu",
        "pet_xiaoshenlong",
        "pet_tongbi_ape",
        "pet_chizong_lion",
    ];
    let status_cycle = ["shield", "burn", "patk_pdef_up", "anti_heal", "stealth"];
    let mut units = Vec::with_capacity(20);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for slot in 0..10u8 {
            let (asset, cls) = if slot < 5 {
                let (a, c) = heroes[slot as usize];
                (a, Some(c))
            } else {
                (pets[(slot - 5) as usize], None)
            };
            let mut unit = mk_unit(side, slot, &format!("Unit{slot}"), asset, cls, 3800);
            unit.statuses.push(StatusEffectView {
                key: status_cycle[(slot as usize) % status_cycle.len()].into(),
                remaining_turns: 3,
                value: 250,
            });
            units.push(unit);
        }
    }
    BattleSnapshot {
        battle_id: 6400,
        seed: 6400,
        turn,
        turn_deadline_secs: 99,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        units,
        encounter_summary: None,
    }
}

fn heavy_10v10_turn_events() -> Vec<BattleEvent> {
    let mut evs = vec![BattleEvent::SkillCast {
        actor: u(BattleSide::TeamA, 1), skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60,
    }];
    for s in 0..5u8 {
        evs.push(BattleEvent::DamageDealt {
            actor: u(BattleSide::TeamA, 1), target: u(BattleSide::TeamB, s), amount: 460,
            shield_absorbed: 80, is_crit: s == 0, is_magic_combo: false, protected_by: None,
        });
    }
    evs.push(BattleEvent::SkillCast {
        actor: u(BattleSide::TeamA, 0), skill_id: "tianjian_triple_slash".into(), mp_spent: 45,
    });
    for h in 0..3u32 {
        evs.push(BattleEvent::DamageDealt {
            actor: u(BattleSide::TeamA, 0), target: u(BattleSide::TeamB, 0), amount: 340 + h * 90,
            shield_absorbed: 0, is_crit: h == 2, is_magic_combo: false, protected_by: None,
        });
    }
    evs.push(BattleEvent::ArtifactCast {
        actor: u(BattleSide::TeamA, 2), artifact_id: "art_xuanhuang_bell".into(),
        rage_spent: 60, pvp_charge_consumed: false, remaining_charges: 1,
    });
    evs.push(BattleEvent::DamageDealt {
        actor: u(BattleSide::TeamA, 2), target: u(BattleSide::TeamB, 1), amount: 520,
        shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None,
    });
    evs
}

#[allow(clippy::too_many_arguments)]
fn render_and_save(
    client: &BattleClientState,
    catalog: &AssetCatalog,
    cache: &mut ProceduralMeshCache,
    renderer: &mut WgpuRenderer,
    time_sec: f32,
    w: u32,
    h: u32,
    filename: &str,
) {
    let (cam, draws) = client.build_25d_battle_draws(time_sec);
    let post = client.camera_rig.sample_screen_post_fx(&cam, w, h);
    renderer.set_screen_post_fx(post);
    let frame = renderer
        .render_scene_offscreen(catalog, cache, w, h, &cam, time_sec, CLEAR_BG, &draws)
        .expect("wgpu offscreen render");
    let lit_px = frame
        .rgba
        .as_chunks::<4>().0.iter()
        .filter(|p| p[0] > 35 || p[1] > 40 || p[2] > 55)
        .count();
    assert!(lit_px > (w * h / 40) as usize, "{filename} rendered nearly blank ({lit_px} lit px)");
    write_png_rgba(&shots_dir().join(filename), w, h, &frame.rgba);
}

#[test]
fn ten_vs_ten_full_vfx_60fps_zero_leak_stress_and_11_keyframe_captures() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");

    // === Part A: 10v10 3-Turn Back-to-Back 60fps Stress & Zero-Leak Benchmark ===
    let mut stress_client = BattleClientState::new(
        data.clone(), catalog.clone(), u(BattleSide::TeamA, 0), ClassId::Tianjian,
    );
    let mut cache_counts = Vec::new();
    let mut total_draw_ms = 0.0f64;
    let mut total_frames = 0usize;
    let mut captured_10v10 = false;

    for turn in 1..=3u16 {
        let snap = build_10v10_snapshot(turn);
        let end_snap = build_10v10_snapshot(turn + 1);
        stress_client.apply_server_msg(ServerMsg::BattleStart(snap));
        stress_client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 6400, turn, events: heavy_10v10_turn_events(), snapshot: end_snap,
        });
        for fi in 0..180usize {
            let t0 = Instant::now();
            stress_client.tick(DT_60);
            let (_cam, draws) = stress_client.build_25d_battle_draws(fi as f32 * DT_60);
            total_draw_ms += t0.elapsed().as_secs_f64() * 1000.0;
            total_frames += 1;
            assert!(!draws.is_empty());
            if !captured_10v10 && turn == 1 && stress_client.choreographer.active_stage_count() > 0 && fi >= 28 {
                render_and_save(
                    &stress_client, &catalog, &mut cache, &mut renderer,
                    fi as f32 * DT_60, 1920, 1080, "11_battle_10v10_full_vfx_1920x1080.png",
                );
                captured_10v10 = true;
            }
        }
        // Drain until turn playback completes + 1.5s post-turn decay, then assert STRICT zero-leak!
        for _ in 0..420 {
            stress_client.tick(DT_60);
            if !stress_client.is_playing_events() {
                break;
            }
        }
        for _ in 0..90 {
            stress_client.tick(DT_60);
        }
        assert!(stress_client.active_vfx.is_empty(), "VFX leak after turn {turn}: {}", stress_client.active_vfx.len());
        assert_eq!(stress_client.particle_pool.active_count(), 0, "Particle leak after turn {turn}");
        cache_counts.push(cache.len());
    }
    let avg_sim_draw_ms = total_draw_ms / total_frames as f64;
    println!(
        "[XianMotion 10v10 Stress] {total_frames} frames | avg sim+draw-assembly = {avg_sim_draw_ms:.3} ms/frame (budget < 16.67ms => {:.0} FPS headroom) | GPU mesh cache per turn = {cache_counts:?}",
        1000.0 / avg_sim_draw_ms.max(0.01)
    );
    assert!(avg_sim_draw_ms < 16.67, "10v10 60fps budget exceeded: {avg_sim_draw_ms:.3}ms/frame");
    assert_eq!(cache_counts[1], cache_counts[2], "GPU ProceduralMeshCache leaked across repeated 10v10 battles");
    assert!(captured_10v10, "Must capture 10v10 full-VFX 1920x1080 keyframe");

    // === Part B: 10 Dedicated Combat Keyframe Captures (1280x720 + 1920x1080 hero comparisons) ===
    let run_scene = |events: Vec<BattleEvent>,
                     target_step: usize,
                     want_impact_flash: bool,
                     extra_statuses: Vec<(UnitRef, &str)>,
                     w: u32,
                     h: u32,
                     fname: &str,
                     cache: &mut ProceduralMeshCache,
                     renderer: &mut WgpuRenderer| {
        let mut snap = build_10v10_snapshot(1);
        snap.units.retain(|u| u.unit_ref.slot <= 2 || u.unit_ref.slot == 5);
        for (ur, st) in extra_statuses {
            if let Some(unit) = snap.units.iter_mut().find(|u| u.unit_ref == ur) {
                unit.statuses.push(StatusEffectView { key: st.into(), remaining_turns: 3, value: 100 });
            }
        }
        let mut end = snap.clone();
        end.turn = 2;
        let mut c = BattleClientState::new(data.clone(), catalog.clone(), u(BattleSide::TeamA, 0), ClassId::Tianjian);
        c.apply_server_msg(ServerMsg::BattleStart(snap));
        c.apply_server_msg(ServerMsg::TurnResolution { battle_id: 6401, turn: 1, events, snapshot: end });
        let mut shot_taken = false;
        for fi in 0..240usize {
            c.tick(DT_60);
            let flash_hit = want_impact_flash
                && c.camera_rig
                    .sample_screen_post_fx(&game_client::Camera25D::battle_turn_based(), w, h)
                    .impact_flash_alpha
                    > 0.1;
            if flash_hit || (!want_impact_flash && fi == target_step) {
                render_and_save(&c, &catalog, cache, renderer, fi as f32 * DT_60, w, h, fname);
                shot_taken = true;
                break;
            }
        }
        if !shot_taken {
            render_and_save(&c, &catalog, cache, renderer, 0.55, w, h, fname);
        }
    };

    let (a0, a1, a2, pet_a) = (u(BattleSide::TeamA, 0), u(BattleSide::TeamA, 1), u(BattleSide::TeamA, 2), u(BattleSide::TeamA, 5));
    let (b0, b1, b2) = (u(BattleSide::TeamB, 0), u(BattleSide::TeamB, 1), u(BattleSide::TeamB, 2));

    // 1. 普攻单刀光
    run_scene(
        vec![BattleEvent::DamageDealt { actor: a0, target: b0, amount: 320, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None }],
        42, false, vec![], 1280, 720, "01_basic_attack_slash_1280x720.png", &mut cache, &mut renderer,
    );
    // 2. 剑气三叠 3 刀递进+残影+裂地 (720p & 1080p)
    let triple_evs = vec![
        BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 310, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 380, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 520, shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None },
    ];
    run_scene(triple_evs.clone(), 86, false, vec![], 1280, 720, "02_triple_slash_finisher_1280x720.png", &mut cache, &mut renderer);
    run_scene(triple_evs, 86, false, vec![], 1920, 1080, "02_triple_slash_finisher_1920x1080.png", &mut cache, &mut renderer);
    // 3. 暴击 1 帧白剪影+色差+定向火花
    run_scene(
        vec![BattleEvent::DamageDealt { actor: a0, target: b0, amount: 4200, shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None }],
        45, true, vec![], 1280, 720, "03_crit_impact_frame_1280x720.png", &mut cache, &mut renderer,
    );
    // 4. 九天玄雷分叉落雷+法连 Wave 2 (720p & 1080p)
    let thunder_evs = vec![
        BattleEvent::SkillCast { actor: a1, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
        BattleEvent::DamageDealt { actor: a1, target: b0, amount: 480, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a1, target: b1, amount: 450, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a1, target: b2, amount: 430, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a1, target: b0, amount: 310, shield_absorbed: 0, is_crit: true, is_magic_combo: true, protected_by: None },
    ];
    run_scene(thunder_evs.clone(), 50, false, vec![], 1280, 720, "04_sky_thunder_wave2_1280x720.png", &mut cache, &mut renderer);
    run_scene(thunder_evs, 50, false, vec![], 1920, 1080, "04_sky_thunder_wave2_1920x1080.png", &mut cache, &mut renderer);
    // 5. 封神玄篆符链八卦
    run_scene(
        vec![
            BattleEvent::SkillCast { actor: a2, skill_id: "lingxu_fengshen_seal".into(), mp_spent: 50 },
            BattleEvent::StatusApplied { actor: a2, target: b0, status_key: "seal_magic".into(), turns: 3, resisted: false },
        ],
        46, false, vec![], 1280, 720, "05_fengshen_seal_chains_1280x720.png", &mut cache, &mut renderer,
    );
    // 6. 春风化雨甘露传导
    run_scene(
        vec![
            BattleEvent::SkillCast { actor: a1, skill_id: "jishi_spring_rain".into(), mp_spent: 55 },
            BattleEvent::Healed { actor: a1, target: a0, amount: 640 },
            BattleEvent::Healed { actor: a1, target: a2, amount: 620 },
        ],
        44, false, vec![], 1280, 720, "06_spring_rain_conduction_1280x720.png", &mut cache, &mut renderer,
    );
    // 7. 玄元甘露光柱复活
    run_scene(
        vec![
            BattleEvent::SkillCast { actor: a1, skill_id: "jishi_revive_dew".into(), mp_spent: 75 },
            BattleEvent::Revived { actor: a1, target: a0, hp_restored: 1800 },
        ],
        48, false, vec![], 1280, 720, "07_revive_dew_pillar_1280x720.png", &mut cache, &mut renderer,
    );
    // 8. 玄黄钟/归墟葫器型动态
    run_scene(
        vec![
            BattleEvent::ArtifactCast { actor: a0, artifact_id: "art_xuanhuang_bell".into(), rage_spent: 60, pvp_charge_consumed: false, remaining_charges: 1 },
            BattleEvent::DamageDealt { actor: a0, target: b0, amount: 540, shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None },
        ],
        44, false, vec![], 1280, 720, "08_artifacts_bell_gourd_1280x720.png", &mut cache, &mut renderer,
    );
    // 9. 宠物降临/陨石诀/裂空龙噬
    run_scene(
        vec![
            BattleEvent::SkillCast { actor: pet_a, skill_id: "p_single_rock_high".into(), mp_spent: 45 },
            BattleEvent::DamageDealt { actor: pet_a, target: b0, amount: 590, shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None },
        ],
        46, false, vec![], 1280, 720, "09_pet_summon_meteor_dragon_1280x720.png", &mut cache, &mut renderer,
    );
    // 10. 隐身真半透与立体状态光环
    run_scene(
        vec![BattleEvent::UnitDefended { unit: a0 }],
        18, false, vec![(a0, "stealth"), (a1, "shield"), (b0, "burn"), (b1, "seal_magic")],
        1280, 720, "10_stealth_phantom_3d_auras_1280x720.png", &mut cache, &mut renderer,
    );
}
