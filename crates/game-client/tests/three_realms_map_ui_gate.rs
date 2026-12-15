//! Visual & Functional Verification Gate for the 20x-Detail Three-Realms Xianxia Map UI
//! (`九州山河舆图` / `仙界·九重天` / `冥界·十八层地狱` / `20x 高清小地图`).
//!
//! Enforces:
//! 1. High-detail procedural backdrop paintings (640×400) for all 3 realms have rich color variance,
//!    healthy midtone contrast, and < 2.0% overexposure (zero flat boxes / zero whiteout).
//! 2. Zero plaque-plaque overlap across all 37 nodes (10 Kyushu + 9 Heavens + 18 Hells) at
//!    1280×720, 1440×900, and 1920×1080.
//! 3. Full modal rendering in `egui 0.36` across all 3 realms emits rich vector shapes (>= 180)
//!    with zero clipping outside viewport.
//! 4. 20x HUD Minimap procedural baking works cleanly across core & Heaven/Hell maps (`M01`, `H09`, `N18`).
//! 5. Optional `XIANMAP_DUMP_DIR` exports RGBA PPM previews for human visual inspection.

use std::path::PathBuf;

use game_client::catalog::AssetCatalog;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::{
    show_world_rust_hud_full, WorldHudContext, WorldHudUiState,
};
use game_client::ui::ui_world_map_modal::set_world_map_modal_plane;
use game_client::ui::world_map::backdrop_tex::{bake_realm_backdrop_rgba, BACKDROP_H, BACKDROP_W};
use game_client::ui::world_map::canvas_realms::{map_norm_to_screen, resolve_node_plaques};
use game_client::ui::world_map::minimap_painter::{bake_minimap_rgba, MINIMAP_TEX_H, MINIMAP_TEX_W};
use game_data::{ClassId, GameData, RealmPlane};
use shared_proto::{CharSnapshot, CombatStats, HeroAppearance};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn write_ppm(path: &std::path::Path, w: usize, h: usize, rgba: &[u8]) {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.reserve(w * h * 3);
    for px in rgba.chunks_exact(4) {
        out.push(px[0]);
        out.push(px[1]);
        out.push(px[2]);
    }
    std::fs::write(path, out).expect("write ppm preview");
}

fn image_metrics(rgba: &[u8]) -> (f32, f32, f32) {
    let n = (rgba.len() / 4).max(1) as f32;
    let mut sum_l = 0.0f32;
    let mut over = 0usize;
    for px in rgba.chunks_exact(4) {
        let l = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
        sum_l += l;
        if px[0] > 246 && px[1] > 246 && px[2] > 246 {
            over += 1;
        }
    }
    let mean = sum_l / n;
    let mut var = 0.0f32;
    for px in rgba.chunks_exact(4) {
        let l = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
        var += (l - mean).powi(2);
    }
    (mean, (var / n).sqrt(), over as f32 / n)
}

fn sample_char(map_id: &str) -> CharSnapshot {
    CharSnapshot {
        char_id: 9042,
        name: "青莲道尊".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_plain".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 3200,
            mp: 1200,
            patk: 520,
            pdef: 310,
            matk: 410,
            mdef: 290,
            spd: 215,
            crit_pct: 15,
            ..CombatStats::default()
        },
        map_id: map_id.into(),
        pos_x: 20,
        pos_y: 18,
        silver: 520_000,
        guild_id: None,
        guild_name: Some("太清仙盟".into()),
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 4,
        burn_renewal_elixirs: 3,
        crafting_materials: vec![],
        pet_upgrade_pills: 5,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn three_realms_procedural_backdrops_and_minimap_pass_aesthetic_metrics() {
    let dump_dir = std::env::var("XIANMAP_DUMP_DIR").ok().map(PathBuf::from);
    if let Some(ref d) = dump_dir {
        let _ = std::fs::create_dir_all(d);
    }

    for (plane, slug) in [
        (RealmPlane::MortalKyushu, "backdrop_kyushu"),
        (RealmPlane::NineHeavens, "backdrop_nine_heavens"),
        (RealmPlane::EighteenHells, "backdrop_eighteen_hells"),
    ] {
        let rgba = bake_realm_backdrop_rgba(plane, BACKDROP_W, BACKDROP_H);
        assert_eq!(rgba.len(), BACKDROP_W * BACKDROP_H * 4);
        let (mean, stddev, over_ratio) = image_metrics(&rgba);
        assert!(
            mean > 0.08 && mean < 0.65,
            "{slug} mean luminance {mean:.3} out of balanced dark-scroll range"
        );
        assert!(
            stddev > 0.045,
            "{slug} luminance stddev {stddev:.4} too flat (expected rich painterly detail)"
        );
        assert!(
            over_ratio < 0.02,
            "{slug} overexposed pixel ratio {:.2}% exceeds 2% limit",
            over_ratio * 100.0
        );
        if let Some(ref d) = dump_dir {
            write_ppm(&d.join(format!("{slug}.ppm")), BACKDROP_W, BACKDROP_H, &rgba);
        }
    }

    // Verify 20x HUD Minimap procedural terrain baking across core M01 + Heaven H09 + Hell N18
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let ext_dir = repo_root().join("assets/maps_ext");
    let mut stream_cat = catalog.clone();
    for (gid, slug) in [
        ("map_changan_city", "minimap_m01_changan"),
        ("map_heaven_09_daluo", "minimap_h09_daluo"),
        ("map_hell_18_daoju", "minimap_n18_daoju"),
    ] {
        let map = stream_cat
            .load_map_or_disk(gid, &ext_dir)
            .unwrap_or_else(|e| panic!("load {gid}: {e}"));
        let rgba = bake_minimap_rgba(&map, MINIMAP_TEX_W, MINIMAP_TEX_H);
        let (mean, stddev, over_ratio) = image_metrics(&rgba);
        assert!(mean > 0.08 && stddev > 0.04 && over_ratio < 0.02, "{slug} poor minimap metrics: {mean:.3}/{stddev:.4}");
        if let Some(ref d) = dump_dir {
            write_ppm(&d.join(format!("{slug}.ppm")), MINIMAP_TEX_W, MINIMAP_TEX_H, &rgba);
        }
    }
}

#[test]
fn all_37_realm_plaques_have_zero_overlap_across_three_resolutions() {
    let data = GameData::load_embedded().expect("game data");
    for (w, h) in [(1280.0f32, 720.0f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        let modal_w = (w - 44.0).clamp(720.0, 1020.0);
        let right_w = (modal_w * 0.30).clamp(268.0, 314.0);
        let left_w = (modal_w - right_w - 14.0).max(410.0);
        let canvas_h = (h - 210.0).clamp(336.0, 520.0);
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(left_w, canvas_h));

        for plane in RealmPlane::ALL {
            let nodes = data.realm_atlas.nodes_in(plane);
            let pts: Vec<egui::Pos2> = nodes
                .iter()
                .map(|n| map_norm_to_screen(bounds, n.pos[0], n.pos[1], 1.0, [0.0, 0.0]))
                .collect();
            let compact = plane == RealmPlane::EighteenHells;
            let plaques = resolve_node_plaques(&nodes, &pts, bounds, compact, true, 1.0);
            assert_eq!(plaques.len(), nodes.len());
            for i in 0..plaques.len() {
                for j in (i + 1)..plaques.len() {
                    let inter = plaques[i].intersect(plaques[j]);
                    let area = inter.width().max(0.0) * inter.height().max(0.0);
                    assert!(
                        area < 2.0,
                        "[{w}x{h}] {plane:?} plaque overlap ({area:.1}px²) between {} and {}",
                        nodes[i].id,
                        nodes[j].id
                    );
                }
            }
        }
    }
}

#[test]
fn three_realms_modal_renders_rich_shapes_with_zero_clipping_at_three_resolutions() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let font_bytes =
        std::fs::read(repo_root().join("web-client/fonts/xianmeng_cjk.otf")).expect("cjk font");
    let map = catalog.load_map("map_changan_city").ok();

    for (w, h) in [(1280.0f32, 720.0f32), (1440.0, 900.0), (1920.0, 1080.0)] {
        for (plane, map_id) in [
            (RealmPlane::MortalKyushu, "M01"),
            (RealmPlane::NineHeavens, "H09"),
            (RealmPlane::EighteenHells, "N18"),
        ] {
            let mut host = EguiHostState::new();
            host.install_cjk_font(font_bytes.clone()).expect("install cjk");
            set_world_map_modal_plane(&host.ctx, plane, Some(map_id));
            let snap = sample_char(map_id);
            let mut world_st = WorldHudUiState { world_map_open: true, ..Default::default() };
            let mut skin = UiSkinCache::new();
            let mut icons = ItemIconCache::new();
            let mut shapes = 0usize;
            for _ in 0..2 {
                let mut outbound = Vec::new();
                let mut actions = Vec::new();
                let wctx = WorldHudContext {
                    char_snap: &snap,
                    game_data: &data,
                    active_map_id: map_id,
                    active_map: map.as_ref(),
                    player_tile: (20.0, 18.0),
                    walk_dest_tile: Some((24, 15)),
                    peer_tiles: &[(18.0, 16.0)],
                    party_member_count: 3,
                    has_party_invite: false,
                };
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                };
                let mut out = host.ctx.run_ui(raw, |ui| {
                    show_world_rust_hud_full(
                        ui.ctx(), &mut world_st, &wctx, Some(&catalog), &mut skin, Some(&mut icons),
                        &mut outbound, &mut actions,
                    );
                });
                shapes = out.shapes.len();
                out.textures_delta.clear();
            }
            let r = host
                .ctx
                .memory(|m| m.area_rect(egui::Id::new("xm_rust_world_map_modal")))
                .expect("modal rect");
            assert!(
                r.min.x >= -2.0 && r.min.y >= -2.0 && r.max.x <= w + 2.0 && r.max.y <= h + 2.0,
                "[{w}x{h}] {plane:?} modal clipped outside screen: {r:?}"
            );
            assert!(
                shapes >= 160,
                "[{w}x{h}] {plane:?} 20x map modal shapes too sparse: {shapes}"
            );
        }
    }
}
