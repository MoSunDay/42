//! End-to-End 20x Summoned Beast Aesthetic, Chart, Adaptive Portrait & 86-Skill-Icon CI Gate.
//!
//! Enforces:
//! 1. 100% 1:1 bijection between `GameData.pet_skills` (38×2 + 10 = 86) & `ALL_PET_SKILL_ICON_IDS` + GPU cache;
//! 2. All 32 pet archetypes render balanced adaptive 3/4 portraits + transparent 360° turntables
//!    (zero empty renders, zero whiteout, plus exports visual inspection contact sheets);
//! 3. All 4 Pet Workbench tabs render cleanly with full catalog/skin/icon caches across
//!    1280×720, 1440×900, and 1920×1080 viewports.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use game_client::assets::catalog::AssetCatalog;
use game_client::rendering::pet_portrait_framing::{
    portrait_framing_for_creature, render_pet_stage_turntable_rgba,
};
use game_client::rendering::portrait_studio::{render_asset_portrait_studio_rgba, PortraitTheme};
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::pet_workbench::{PetWorkbenchState, PetWorkbenchTab};
use game_client::ui::ui_pet_workbench::show_pet_workbench_window_with_catalog;
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_theme::apply_guofeng_theme;
use game_core::evaluate_pet_rating;
use game_data::{ClassId, GameData, Grade, MedicineCategory, PetRole};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, MedicineStack, PetBookStack, PetSnapshot,
};
use xianforge_core::{render_pet_skill_icon_rgba, RgbaImage, ALL_PET_SKILL_ICON_IDS};

fn write_rgba_png(path: &Path, img: &RgbaImage) {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if (c & 1) != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        !c
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let stride = (img.width as usize) * 4;
    let mut raw = Vec::with_capacity((stride + 1) * img.height as usize);
    for y in 0..(img.height as usize) {
        raw.push(0);
        raw.extend_from_slice(&img.data[y * stride..(y + 1) * stride]);
    }
    // Minimal stored-block zlib stream (zero external compression deps)
    let mut z = Vec::with_capacity(raw.len() + raw.len() / 65000 * 5 + 16);
    z.push(0x78);
    z.push(0x01);
    let mut off = 0usize;
    while off < raw.len() {
        let len = (raw.len() - off).min(65535);
        let last = if off + len >= raw.len() { 1u8 } else { 0u8 };
        z.push(last);
        z.extend_from_slice(&(len as u16).to_le_bytes());
        z.extend_from_slice(&(!(len as u16)).to_le_bytes());
        z.extend_from_slice(&raw[off..off + len]);
        off += len;
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(z.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&img.width.to_be_bytes());
    ihdr.extend_from_slice(&img.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &z);
    push_chunk(&mut png, b"IEND", &[]);
    fs::write(path, png).expect("write png");
}

fn build_sample_pet(
    data: &GameData,
    pet_id: u64,
    arch_id: &str,
    apt: u16,
    skills: &[&str],
    burn: bool,
    slot: Option<u8>,
) -> PetSnapshot {
    let arch = data.pet(arch_id).expect("archetype");
    let sv: Vec<String> = skills.iter().map(|s| (*s).to_string()).collect();
    let (bd, grade) = evaluate_pet_rating(data, apt, &sv);
    PetSnapshot {
        pet_id,
        archetype_id: arch_id.to_string(),
        name: arch.name.clone(),
        role: arch.role,
        grade,
        aptitude: apt,
        traits: Vec::new(),
        skills: sv,
        rating_score: bd.total_score,
        rating_breakdown: bd,
        generation: 2,
        burn_active: burn,
        burn_war_epoch: if burn { Some(1) } else { None },
        stats: CombatStats {
            hp: 3120,
            mp: 1080,
            patk: 820,
            pdef: 610,
            matk: 940,
            mdef: 640,
            spd: 468,
            ..CombatStats::default()
        },
        loadout_slot: slot,
        tradable: grade.is_tradable() && !burn,
    }
}

fn sample_char_with_rich_pets(data: &GameData) -> CharSnapshot {
    let pets = vec![
        build_sample_pet(
            data,
            9000,
            "pet_jiuwei_fox",
            124,
            &[
                "sp_ninefold_flare",
                "p_magic_amp_high",
                "p_magic_crit_high",
                "p_magic_combo_high",
                "p_revive_lotus_high",
                "p_perception_low",
            ],
            false,
            Some(0),
        ),
        build_sample_pet(
            data,
            9001,
            "pet_cangyuan_chi",
            116,
            &[
                "sp_dragon_rend",
                "p_phys_crit_high",
                "p_phys_combo_high",
                "p_lifesteal_low",
                "p_might_low",
            ],
            true,
            Some(1),
        ),
        build_sample_pet(
            data,
            9002,
            "pet_yunling",
            106,
            &["sp_gale_purify", "p_swift_high", "p_swift_feed_high", "p_stealth_low"],
            false,
            Some(2),
        ),
        build_sample_pet(
            data,
            9003,
            "pet_xuanjia_turtle",
            98,
            &["sp_bastion_oath", "p_iron_guard_high", "p_vitality_low", "p_fortitude_low"],
            false,
            None,
        ),
    ];

    CharSnapshot {
        char_id: 42,
        name: "青莲道尊".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: Default::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 8,
        talents: Vec::new(),
        stats: CombatStats { spd: 420, ..CombatStats::default() },
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 180_000,
        guild_id: None,
        guild_name: None,
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets,
        gems: Vec::new(),
        medicines: vec![
            MedicineStack {
                medicine_id: "med_hp_bing".into(),
                grade: Grade::Bing,
                category: MedicineCategory::HealHp,
                count: 6,
                tradable: true,
            },
            MedicineStack {
                medicine_id: "med_cleanse_yi".into(),
                grade: Grade::Yi,
                category: MedicineCategory::CleanseSeal,
                count: 4,
                tradable: true,
            },
        ],
        spirit_anchor_jades: 3,
        burn_renewal_elixirs: 2,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 8,
        pet_skill_books: vec![
            PetBookStack { skill_id: "p_phys_crit_low".into(), count: 3 },
            PetBookStack { skill_id: "p_revive_lotus_low".into(), count: 2 },
            PetBookStack { skill_id: "p_swift_low".into(), count: 4 },
        ],
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn all_86_game_data_pet_skills_map_1_to_1_to_sdf_badges_and_cache() {
    let data = GameData::load_embedded().expect("game data");
    let mut expected = BTreeSet::new();
    for fam in &data.pet_skills.general_families {
        expected.insert(fam.low.id.as_str());
        expected.insert(fam.high.id.as_str());
    }
    for sp in &data.pet_skills.special_skills {
        expected.insert(sp.id.as_str());
    }
    let actual: BTreeSet<&str> = ALL_PET_SKILL_ICON_IDS.iter().copied().collect();
    assert_eq!(expected.len(), 86, "GameData must define 86 pet skills");
    assert_eq!(expected, actual, "ALL_PET_SKILL_ICON_IDS must match GameData.pet_skills 1:1");

    let ctx = egui::Context::default();
    let mut cache = ItemIconCache::new();
    for &id in ALL_PET_SKILL_ICON_IDS {
        let tid = cache.ensure_pet_skill_icon(&ctx, id, 64);
        assert!(tid.is_some(), "ItemIconCache must load SDF badge for {id}");
    }
    assert_eq!(cache.len(), 86);
}

#[test]
fn all_32_pet_archetypes_adaptive_portrait_framing_and_turntable_audit() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("asset catalog");
    assert_eq!(data.pets.archetypes.len(), 32);

    let cell = 128u32;
    let pad = 10u32;
    let cols = 8u32;
    let rows = (32u32).div_ceil(cols);
    let mut portrait_sheet =
        RgbaImage::filled(cols * (cell + pad) + pad, rows * (cell + pad) + pad, [14, 18, 28, 255]);

    for (idx, arch) in data.pets.archetypes.iter().enumerate() {
        let grade = match arch.role {
            PetRole::PhysicalBurst => Grade::Jia,
            PetRole::MagicFinisher => Grade::Yi,
            PetRole::SpeedSupport => Grade::Bing,
            PetRole::TurtleTank => Grade::Ding,
            PetRole::ShieldGuard => Grade::Jia,
        };
        let model = catalog
            .compile_visual_with_grade(&arch.asset_id, grade)
            .unwrap_or_else(|e| panic!("compile {} failed: {e}", arch.asset_id));
        let framing = portrait_framing_for_creature(&model);
        assert!(
            (0.44..=0.96).contains(&framing.half_h_frac),
            "{} framing half_h_frac {} out of bounds",
            arch.asset_id,
            framing.half_h_frac
        );

        let portrait = render_asset_portrait_studio_rgba(
            &catalog,
            &arch.asset_id,
            PortraitTheme::SpiritPet(grade),
            Some(grade),
            cell,
        )
        .unwrap_or_else(|e| panic!("portrait {} failed: {e}", arch.asset_id));
        assert_eq!(portrait.width, cell);

        let tt = render_pet_stage_turntable_rgba(&catalog, &arch.asset_id, grade, 30.0, cell)
            .unwrap_or_else(|e| panic!("turntable {} failed: {e}", arch.asset_id));
        let opaque = tt.data.chunks_exact(4).filter(|px| px[3] > 200).count();
        let cov = opaque as f32 / (cell * cell) as f32;
        assert!(
            (0.06..=0.82).contains(&cov),
            "{} turntable opaque coverage {cov:.3} out of natural framing range [0.06, 0.82]",
            arch.asset_id
        );

        let cx = (idx as u32) % cols;
        let cy = (idx as u32) / cols;
        portrait_sheet.blit(
            &portrait,
            (pad + cx * (cell + pad)) as i32,
            (pad + cy * (cell + pad)) as i32,
        );
    }

    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/xianling_audit");
    let _ = fs::create_dir_all(&out_dir);
    write_rgba_png(&out_dir.join("pet_32_portraits_sheet.png"), &portrait_sheet);

    let sk_cols = 10u32;
    let sk_rows = (ALL_PET_SKILL_ICON_IDS.len() as u32).div_ceil(sk_cols);
    let mut sk_sheet = RgbaImage::filled(
        sk_cols * (cell + pad) + pad,
        sk_rows * (cell + pad) + pad,
        [14, 18, 28, 255],
    );
    for (i, &sid) in ALL_PET_SKILL_ICON_IDS.iter().enumerate() {
        let badge = render_pet_skill_icon_rgba(sid, cell);
        let cx = (i as u32) % sk_cols;
        let cy = (i as u32) / sk_cols;
        sk_sheet.blit(
            &badge,
            (pad + cx * (cell + pad)) as i32,
            (pad + cy * (cell + pad)) as i32,
        );
    }
    write_rgba_png(&out_dir.join("pet_skill_icons_contact_sheet.png"), &sk_sheet);
}

#[test]
fn pet_workbench_4_tabs_render_cleanly_at_three_resolutions_with_full_catalog_and_caches() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("asset catalog");
    let snap = sample_char_with_rich_pets(&data);

    let mut state = PetWorkbenchState::new(data);
    state.sync_snapshot(snap);
    state.book_drawer_open = true;
    state.fusion_main_pet_id = Some(9000);
    state.fusion_sub_pet_id = Some(9002);

    let mut skin = UiSkinCache::default();
    let mut icon_cache = ItemIconCache::new();
    let mut outbound: Vec<ClientMsg> = Vec::new();

    for &(w, h) in &[(1280.0_f32, 720.0_f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let ctx = egui::Context::default();
        apply_guofeng_theme(&ctx);
        for tab in [
            PetWorkbenchTab::RosterAndSkills,
            PetWorkbenchTab::FusionFurnace,
            PetWorkbenchTab::SpeciesCodex,
            PetWorkbenchTab::BattleMedicines,
        ] {
            state.active_tab = tab;
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            let mut open = true;
            let mut out = ctx.run_ui(raw_input, |ui| {
                show_pet_workbench_window_with_catalog(
                    ui.ctx(),
                    &mut open,
                    &mut state,
                    Some(&catalog),
                    &mut skin,
                    Some(&mut icon_cache),
                    &mut outbound,
                );
            });
            assert!(
                out.shapes.len() > 20,
                "tab {tab:?} at {w}x{h} rendered too few shapes ({})",
                out.shapes.len()
            );
            out.textures_delta.clear();
        }
    }
    assert!(icon_cache.len() >= 8, "expected cached SDF pet skill icons during workbench render");
}
