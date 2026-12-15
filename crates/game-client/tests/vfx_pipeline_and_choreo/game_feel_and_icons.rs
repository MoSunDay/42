use std::collections::HashSet;

use game_client::{
    AssetCatalog, BattleCameraRig, BattleClientState, Camera25D, CameraMotionPreset,
    DelayedSfxQueue, ProceduralAtlas, ProceduralAudioEngine, ProceduralMeshCache, SceneDrawRequest,
    UnitHitFlash, WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{
    render_skill_icon_rgba, render_status_icon_rgba, RgbaImage, ALL_SKILL_AND_PASSIVE_ICON_IDS,
    ALL_STATUS_ICON_IDS,
};

#[test]
fn game_feel_camera_rig_hitstop_hit_flash_and_12_new_combat_sfx_verify_end_to_end() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let data = GameData::load_embedded().expect("game data");

    // 1. Synthesize all 12 new pure Rust physical-modeling combat SFX and assert non-silent, finite, zero-clipping
    let new_sfx_ids = [
        "sfx_ice_cage", "sfx_soul_chime", "sfx_pierce_star", "sfx_shield_break",
        "sfx_mana_drain", "sfx_charge_focus", "sfx_phys_ward", "sfx_antiheal_cut",
        "sfx_lotus_wave", "sfx_triple_combo", "sfx_parry_counter", "sfx_pet_summon",
    ];
    let mut audio = ProceduralAudioEngine::new();
    for sid in new_sfx_ids {
        let buf = catalog
            .synthesize_audio(sid, 0)
            .unwrap_or_else(|e| panic!("New SFX '{sid}' failed synthesis: {e}"));
        assert!(buf.left.len() > 8000, "SFX '{sid}' too short");
        let peak = buf.left.iter().chain(buf.right.iter()).map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.04 && peak <= 1.001 && peak.is_finite(), "SFX '{sid}' bad peak={peak}");
        audio.trigger_sfx(&catalog, sid, 0.9).expect("trigger new SFX");
    }
    // Mix 12 simultaneous voices -> soft-limiter + dynamic polyphonic attenuation guarantees zero clipping (<= 1.0)
    let mut pcm = vec![0.0f32; 4096];
    audio.mix_interleaved_f32(&mut pcm);
    let mix_peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(mix_peak > 0.05 && mix_peak <= 1.0, "Mixed 12-voice output must stay bounded: {mix_peak}");

    // 2. Beat-synced DelayedSfxQueue micro-staggers identical rapid AOE hits by >= 48ms
    let mut q = DelayedSfxQueue::new();
    for _ in 0..5 {
        q.schedule("sfx_thunder_strike", 0.0);
    }
    let mut fired_t = Vec::new();
    let mut t = 0.0f32;
    for _ in 0..40 {
        let mut out = Vec::new();
        q.tick_and_drain(0.015, &mut out);
        t += 0.015;
        for _ in out {
            fired_t.push(t);
        }
    }
    assert_eq!(fired_t.len(), 5, "All 5 staggered AOE SFX must eventually fire");
    assert!(fired_t[4] - fired_t[0] >= 0.16, "5 identical AOE SFX must cascade over >=160ms, got {:?}", fired_t);

    // 3. BattleCameraRig: Standard shakes/zooms/vignettes; Static zeroes all motion cleanly
    let base = Camera25D::battle_turn_based();
    let mut rig = BattleCameraRig::new();
    rig.trigger_shake(0.14, 0.26, 26.0);
    rig.trigger_zoom_punch(0.06, [0.0, 0.5, 0.0], 0.42, 0.32);
    rig.tick(0.06);
    let active_cam = rig.apply_to_camera(base);
    assert!(active_cam.half_height < base.half_height, "Zoom punch must tighten half_height");
    assert!(active_cam.vignette_strength > 0.05, "Spotlight vignette must activate");
    assert!((active_cam.target.x - base.target.x).abs() > 1e-3, "Micro-shake must offset target");

    rig.preset = CameraMotionPreset::Static;
    let static_cam = rig.apply_to_camera(base);
    assert!((static_cam.half_height - base.half_height).abs() < 1e-5);
    assert_eq!(static_cam.vignette_strength, 0.0);

    // 4. Full-body GPU Hit-Flash visibly transforms rendered hero pixels on headless wgpu
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.72, 0.0),
        half_height: 1.25,
        yaw_deg: 0.0,
        pitch_deg: 28.0, roll_deg: 0.0,
        distance: 16.0,
        outline_px: 1.1,
        vignette_strength: 0.0,
    };
    let base_hero = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    let mut flash_hero = base_hero.clone();
    flash_hero.dye_tint = UnitHitFlash::crit_hit().to_flash_dye_tint();
    assert!(flash_hero.dye_tint[3] > 1.5);
    let f0 = renderer.render_scene_offscreen(&catalog, &mut mesh_cache, 160, 160, &cam, 0.0, [0.05, 0.06, 0.10, 1.0], &[base_hero]).unwrap();
    let f1 = renderer.render_scene_offscreen(&catalog, &mut mesh_cache, 160, 160, &cam, 0.0, [0.05, 0.06, 0.10, 1.0], &[flash_hero]).unwrap();
    let flash_px = f0.rgba.as_chunks::<4>().0.iter().zip(f1.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| (b[0] as i32 - a[0] as i32) + (b[1] as i32 - a[1] as i32) > 55)
        .count();
    assert!(flash_px > 350, "Full-body hit-flash must visibly brighten hero pixels, got {flash_px}");

    // 5. Verify hitstop & camera preset wiring on BattleClientState
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let enemy_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let mut client = BattleClientState::new(data, catalog, self_ref, ClassId::Tianjian);
    let snap = BattleSnapshot {
        battle_id: 6601,
        context: BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 7,
        units: vec![
            BattleUnitSnapshot {
                unit_ref: self_ref, name: "剑客".into(), class_id: Some(ClassId::Tianjian),
                is_pet: false, asset_id: "hero_jianxiake".into(),
                hp: 2000, max_hp: 2000, mp: 1000, max_mp: 1000, rage: 100, max_rage: 150,
                shield: 0, alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: Default::default(),
                party_effect: Default::default(),
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
            },
            BattleUnitSnapshot {
                unit_ref: enemy_ref, name: "靶子".into(), class_id: Some(ClassId::Xuanlei),
                is_pet: false, asset_id: "hero_longtaizi".into(),
                hp: 2000, max_hp: 2000, mp: 1000, max_mp: 1000, rage: 50, max_rage: 150,
                shield: 120, alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: Vec::new(),
                formation_pos: Default::default(),
                party_effect: Default::default(),
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
            },
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 6601,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast { actor: self_ref, skill_id: "tianjian_triple_slash".into(), mp_spent: 120 },
            BattleEvent::DamageDealt {
                actor: self_ref, target: enemy_ref, amount: 780, shield_absorbed: 120,
                is_crit: true, is_magic_combo: false, protected_by: None,
            },
        ],
        snapshot: snap,
    });
    client.tick(0.02);
    // Advance through Windup + Approach dash -> DamageDealt crit triggers hitstop, flash & shake!
    for _ in 0..60 {
        client.tick(0.025);
        if !client.unit_hit_flashes.is_empty() {
            break;
        }
    }
    assert!(!client.unit_hit_flashes.is_empty(), "Crit hit must attach UnitHitFlash to target");
    assert!(client.hitstop_remaining_sec > 0.0 || client.camera_rig.current_shake_amplitude() > 0.0);
    // Static mode immediately disables motion & hitstop cleanly
    client.set_camera_motion_preset(CameraMotionPreset::Static);
    assert_eq!(client.hitstop_remaining_sec, 0.0);
    assert_eq!(client.camera_rig.current_shake_amplitude(), 0.0);
}

#[test]
fn procedural_skill_and_status_icons_render_30_plus_distinct_high_contrast_emblems() {
    let data = GameData::load_embedded().expect("game data");
    assert_eq!(ALL_SKILL_AND_PASSIVE_ICON_IDS.len(), 30, "26 active skills + 4 passives");
    assert!(ALL_STATUS_ICON_IDS.len() >= 18, "18+ battle status icons");

    // 1. Verify every active skill and class passive in classes.toml is covered in ALL_SKILL_AND_PASSIVE_ICON_IDS
    let icon_set: HashSet<&str> = ALL_SKILL_AND_PASSIVE_ICON_IDS.iter().copied().collect();
    for cls in &data.classes.classes {
        assert!(
            icon_set.contains(cls.passive.id.as_str()),
            "Class passive '{}' missing from procedural skill icon library",
            cls.passive.id
        );
        for sk in &cls.skills {
            assert!(
                icon_set.contains(sk.id.as_str()),
                "Skill '{}' missing from procedural skill icon library",
                sk.id
            );
        }
    }

    // 2. Render all 30 skill/passive icons at 128x128 & verify non-blank, high-contrast, pairwise unique
    let mut atlas = ProceduralAtlas::new(2048, 2048);
    let mut hashes = HashSet::new();
    let mut rendered_skills = Vec::new();
    for &id in ALL_SKILL_AND_PASSIVE_ICON_IDS {
        let img = render_skill_icon_rgba(id, 128);
        assert_eq!((img.width, img.height), (128, 128));
        let opaque = img.non_transparent_pixels();
        assert!(
            opaque > 11_000,
            "Skill icon '{id}' must fill plaque/medallion richly, got {opaque} opaque px"
        );
        // Check luminance contrast (bright motif vs deep lacquer ink backdrop)
        let (mut min_lum, mut max_lum) = (255u32, 0u32);
        let mut hash: u64 = 0xcbf29ce484222325;
        for px in img.data.as_chunks::<4>().0 {
            if px[3] > 200 {
                let lum = (px[0] as u32 * 3 + px[1] as u32 * 6 + px[2] as u32) / 10;
                min_lum = min_lum.min(lum);
                max_lum = max_lum.max(lum);
            }
            for &b in px {
                hash ^= b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
        assert!(
            max_lum.saturating_sub(min_lum) >= 120,
            "Skill icon '{id}' needs crisp high contrast (min={min_lum}, max={max_lum})"
        );
        assert!(
            hashes.insert(hash),
            "Skill icon '{id}' collided with another icon (zero reuse enforced!)"
        );

        // Verify ProceduralAtlas shelf caching works & hits cache on second request
        let r1 = atlas.get_or_render_skill_icon(id, 96).expect("pack skill icon");
        let r2 = atlas.get_or_render_skill_icon(id, 96).expect("cache hit skill icon");
        assert_eq!(r1, r2);
        rendered_skills.push((id, img));
    }

    // 3. Render all 22 status micro-icons at 48x48 & verify non-blank + pairwise distinct
    let mut status_hashes = HashSet::new();
    let mut rendered_statuses = Vec::new();
    for &st in ALL_STATUS_ICON_IDS {
        let img = render_status_icon_rgba(st, 48);
        assert_eq!((img.width, img.height), (48, 48));
        assert!(img.non_transparent_pixels() > 1_600, "Status icon '{st}' blank");
        let mut hash: u64 = 0xcbf29ce484222325;
        for &b in &img.data {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        assert!(
            status_hashes.insert(hash),
            "Status icon '{st}' collided with another status icon"
        );
        let r1 = atlas.get_or_render_status_icon(st, 32).expect("pack status icon");
        let r2 = atlas.get_or_render_status_icon(st, 32).expect("cache hit status icon");
        assert_eq!(r1, r2);
        rendered_statuses.push((st, img));
    }
    assert!(atlas.icon_cache_hits >= 52);

    // Optional visual inspection sheet when env var XIANFORGE_SAVE_ICON_SHEET is set
    if let Ok(out_path) = std::env::var("XIANFORGE_SAVE_ICON_SHEET") {
        let cols = 7u32;
        let pad = 10u32;
        let cell = 128u32;
        let skill_rows = (rendered_skills.len() as u32).div_ceil(cols);
        let st_cols = 11u32;
        let st_cell = 48u32;
        let st_rows = (rendered_statuses.len() as u32).div_ceil(st_cols);
        let w = cols * (cell + pad) + pad;
        let h = skill_rows * (cell + pad) + pad * 2 + st_rows * (st_cell + pad) + pad;
        let mut sheet = RgbaImage::filled(w, h, [11, 16, 30, 255]);
        for (i, (_, img)) in rendered_skills.iter().enumerate() {
            let cx = (i as u32) % cols;
            let cy = (i as u32) / cols;
            sheet.blit(img, (pad + cx * (cell + pad)) as i32, (pad + cy * (cell + pad)) as i32);
        }
        let st_y0 = skill_rows * (cell + pad) + pad * 2;
        for (i, (_, img)) in rendered_statuses.iter().enumerate() {
            let cx = (i as u32) % st_cols;
            let cy = (i as u32) / st_cols;
            sheet.blit(
                img,
                (pad + cx * (st_cell + pad)) as i32,
                (st_y0 + cy * (st_cell + pad)) as i32,
            );
        }
        let mut ppm = format!("P6\n{} {}\n255\n", sheet.width, sheet.height).into_bytes();
        ppm.reserve((sheet.width * sheet.height * 3) as usize);
        for px in sheet.data.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[0..3]);
        }
        std::fs::write(&out_path, ppm).expect("save icon sheet ppm");
    }
}
