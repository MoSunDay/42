//! XianForge 2.0 — Pure Rust Parametric 3D->2.5D Xianxia Game Asset Modeling Tool & Web Console Platform.
//!
//! Zero Python backend dependencies. Multi-core Rayon rendering, deferred per-pixel Guofeng shader,
//! binary glTF 2.0 (.glb) / OBJ / PNG Sprite Sheet / GIF / HUD Portrait / RPG Icon exporters,
//! unified CUI (CLI + Interactive REPL + .cui Script + Web Terminal), and Multi-Threaded HTTP Console Server.

#![allow(dead_code)]

mod audio;
mod builders;
mod core;
mod cui;
mod maps;
mod render;
mod server;

use std::env;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process;

use cui::CuiContext;

fn resolve_workspace_root() -> PathBuf {
    if let Ok(p) = env::var("XIANFORGE_ROOT") {
        let pb = PathBuf::from(p);
        if pb.join("assets").is_dir() {
            return pb;
        }
    }
    if let Ok(cwd) = env::current_dir() {
        for anc in cwd.ancestors() {
            if anc.join("assets").is_dir() {
                return anc.to_path_buf();
            }
        }
    }
    if let Ok(exe) = env::current_exe() {
        for anc in exe.ancestors() {
            if anc.join("assets").is_dir() {
                return anc.to_path_buf();
            }
        }
    }
    PathBuf::from(".")
}

fn run_interactive_shell(root: &Path) {
    let mut ctx = CuiContext::new(root.join("assets"), root.join("dist"));
    println!("==============================================================");
    println!("  XianForge 2.0 Pure Rust CUI Shell (type 'help' or 'quit')");
    println!("==============================================================");
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line_res in stdin.lock().lines() {
        let prompt = match &ctx.active_id {
            Some(id) => format!("xianforge[{id}]> "),
            None => "xianforge> ".to_string(),
        };
        let Ok(line) = line_res else { break; };
        let t = line.trim();
        if matches!(t, "exit" | "quit" | "q") {
            break;
        }
        if !t.is_empty() {
            let res = ctx.execute_line(t);
            if !res.output.is_empty() {
                println!("{}", res.output);
            }
        }
        print!("{prompt}");
        let _ = stdout.flush();
    }
}

fn main() {
    let root = resolve_workspace_root();
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.is_empty() {
        print_cli_usage();
        return;
    }

    let cmd = raw_args[0].to_lowercase();
    let rest = &raw_args[1..];

    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            print_cli_usage();
        }
        "-v" | "--version" | "version" => {
            println!("xianforge 2.0.0-rust (pure Rust engine, {} Rayon threads)", rayon::current_num_threads());
        }
        "aesthetic-audit" => {
            match render::aesthetic_gate::run_cli_aesthetic_audit(rest) {
                Ok(json) => println!("{json}"),
                Err(msg) => { eprintln!("{msg}"); process::exit(1); }
            }
        }
        "serve" | "console" | "studio" => {
            let mut host = "127.0.0.1".to_string();
            let mut port = 8765u16;
            let mut i = 0usize;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--host" | "-H" if i + 1 < rest.len() => {
                        host = rest[i + 1].clone();
                        i += 2;
                    }
                    "--port" | "-p" if i + 1 < rest.len() => {
                        port = rest[i + 1].parse().unwrap_or(8765);
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            if let Err(e) = server::serve_console(&root, &host, port) {
                eprintln!("Server error: {e}");
                process::exit(1);
            }
        }
        "shell" | "repl" => {
            run_interactive_shell(&root);
        }
        "run" => {
            let Some(script) = rest.first() else {
                eprintln!("Usage: xianforge run <script.cui>");
                process::exit(2);
            };
            let mut ctx = CuiContext::new(root.join("assets"), root.join("dist"));
            match ctx.execute_script(Path::new(script)) {
                Ok(steps) => {
                    for (line, res) in steps {
                        println!("> {line}");
                        if !res.output.is_empty() {
                            println!("{}", res.output);
                        }
                        if !res.ok {
                            process::exit(1);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    process::exit(1);
                }
            }
        }
        _ => {
            // Delegate all modeling/asset commands directly to the unified Rust CUI engine!
            let mut ctx = CuiContext::new(root.join("assets"), root.join("dist"));
            let res = ctx.execute_tokens(&raw_args);
            if !res.output.is_empty() {
                println!("{}", res.output);
            }
            if !res.ok {
                process::exit(1);
            }
        }
    }
}

fn print_cli_usage() {
    println!("XianForge 2.0 — Pure Rust 3D->2.5D Xianxia Game Asset Modeling & Console Platform");
    println!();
    println!("SERVER & INTERACTIVE MODES:");
    println!("  xianforge serve [--host 127.0.0.1] [--port 8765]   Launch Web Console Management Platform");
    println!("  xianforge shell                                    Launch interactive CUI REPL");
    println!("  xianforge run <script.cui>                         Execute CUI batch modeling script");
    println!();
    println!("{}", cui::help_text());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builders::compile_blueprint;
    use crate::core::blueprint::{discover_blueprints, load_blueprint, validate_blueprint};
    use crate::render::glb::export_glb;
    use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};
    use crate::server::{route_request, ConsoleState};
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_all_30_blueprints_validate_and_compile() {
        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");
        let catalog = discover_blueprints(&assets_dir);
        assert!(catalog.len() >= 30, "Expected >= 30 blueprints, found {}", catalog.len());

        let mut categories = std::collections::BTreeSet::new();
        for id in catalog.keys() {
            let (bp, _) = load_blueprint(id, &assets_dir).unwrap_or_else(|e| panic!("load {id}: {e}"));
            let errs = validate_blueprint(&bp);
            assert!(errs.is_empty(), "Validation errors in {id}: {:?}", errs);
            let model = compile_blueprint(&bp).unwrap_or_else(|e| panic!("compile {id}: {e}"));
            assert!(model.vertex_count() > 50, "Too few verts in {id}");
            assert!(model.triangle_count() > 50, "Too few tris in {id}");
            categories.insert(model.category);
        }
        for req in ["character", "npc", "creature", "item", "scene", "vfx"] {
            assert!(categories.contains(req), "Missing category {req}");
        }
    }

    #[test]
    fn test_render_and_glb_export_pipeline() {
        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");
        let samples = ["hero_jianxiake", "hero_xuancaie", "pet_paopao", "item_donghuang_bell", "scene_changan_pavilion", "vfx_fire_lotus"];
        for id in samples {
            let (bp, _) = load_blueprint(id, &assets_dir).expect("load");
            let model = compile_blueprint(&bp).expect("compile");
            let framing = compute_camera_framing(&model, 25.0);
            let anim = if model.category == "vfx" { "play" } else { "idle" };
            let img = render_model_frame(
                &model,
                Some(anim),
                0,
                framing,
                RenderOptions { width: 96, height: 96, yaw_deg: 12.0, pitch_deg: 25.0, ssaa: 2, outline_px: 1.1, shadow: true, bloom: true },
            );
            assert!(img.non_transparent_pixels() > 400, "Rendered frame for {id} is nearly empty!");

            let tmp_glb = std::env::temp_dir().join(format!("xianforge_test_{id}.glb"));
            export_glb(&model, &tmp_glb, None, 0).expect("export glb");
            let bytes = std::fs::read(&tmp_glb).expect("read glb");
            assert!(bytes.len() > 256, "GLB too small for {id}");
            assert_eq!(&bytes[0..4], b"glTF", "Invalid GLB magic");
            assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]), 2, "GLB version must be 2");
            let _ = std::fs::remove_file(&tmp_glb);
        }
    }

    #[test]
    fn test_cui_session_mutations_and_undo() {
        let root = resolve_workspace_root();
        let mut ctx = CuiContext::new(root.join("assets"), root.join("dist"));
        assert!(ctx.execute_line("use hero_jianxiake").ok);
        assert!(ctx.execute_line("set weapon.type spear").ok);
        assert!(ctx.execute_line("tier S ignited").ok);
        assert!(ctx.execute_line("tier B off").ok);
        assert!(ctx.execute_line("dye zhuque").ok);
        assert!(ctx.execute_line("add-part jade_orb crystal torso #67E8F9").ok);
        assert!(ctx.execute_line("undo").ok);
        assert!(ctx.execute_line("redo").ok);
        assert!(ctx.execute_line("validate all").ok);
    }

    #[test]
    fn test_weapon_tier_c_b_a_s_and_ignited_visual_progression() {
        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");
        let cell = 180u32;
        let configs: &[(&str, i64, bool)] = &[
            ("C", 1, false),
            ("B", 2, false),
            ("A", 3, false),
            ("S", 4, false),
            ("S+IGNITED", 4, true),
        ];
        let heroes = ["hero_jianxiake", "hero_longtaizi"];
        let mut sheet = render::RgbaImage::new(cell * configs.len() as u32, cell * heroes.len() as u32);
        sheet.fill_rect(0, 0, sheet.width as i32, sheet.height as i32, [22, 26, 38, 255]);

        for (row, (id, wtype)) in [("hero_jianxiake", "sword"), ("hero_longtaizi", "staff")].iter().enumerate() {
            let (base_bp, _) = load_blueprint(id, &assets_dir).expect("load hero");
            let mut prev_pixels: Option<Vec<u8>> = None;
            for (col, &(_, tier, ignited)) in configs.iter().enumerate() {
                let mut bp = base_bp.clone();
                bp.set_path("weapon.type", core::data::Value::Str((*wtype).into())).unwrap();
                bp.set_path("weapon.tier", core::data::Value::Int(tier)).unwrap();
                bp.set_path("weapon.ignited", core::data::Value::Bool(ignited)).unwrap();
                let model = compile_blueprint(&bp).expect("compile tiered hero");
                let framing = compute_camera_framing(&model, 25.0);
                let img = render_model_frame(
                    &model,
                    Some("idle"),
                    0,
                    framing,
                    RenderOptions { width: cell, height: cell, yaw_deg: 22.0, pitch_deg: 25.0, ssaa: 2, outline_px: 1.1, shadow: true, bloom: true },
                );
                assert!(img.non_transparent_pixels() > 1500);
                if let Some(prev) = &prev_pixels {
                    let changed = prev
                        .as_chunks::<4>().0.iter()
                        .zip(img.data.as_chunks::<4>().0.iter())
                        .filter(|(a, b)| {
                            u16::from(a[0].abs_diff(b[0]))
                                + u16::from(a[1].abs_diff(b[1]))
                                + u16::from(a[2].abs_diff(b[2]))
                                > 24
                        })
                        .count();
                    assert!(changed > 40, "{id} tier {tier} (ignited={ignited}) must visibly differ from previous tier, changed={changed}");
                }
                prev_pixels = Some(img.data.clone());
                sheet.blit(&img, (col as i32) * (cell as i32), (row as i32) * (cell as i32));
            }
        }
        if let Ok(out_path) = std::env::var("XIANFORGE_DUMP_TIERS_PNG") {
            let _ = sheet.save_png(std::path::Path::new(&out_path));
        }
    }

    #[test]
    fn test_3d_physics_and_border_audit_gate_passes_all_heroes_creatures_and_mounts() {
        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");

        let targets = [
            ("hero_jianxiake", "character"),
            ("hero_longtaizi", "character"),
            ("hero_xuancaie", "character"),
            ("hero_lingxugong", "character"),
            ("boss_star_mansion", "character"),
            ("boss_hexagram_sovereign", "character"),
            ("pet_paopao", "creature"),
            ("pet_dahaigui", "creature"),
            ("pet_linghu", "creature"),
            ("pet_xiaoshenlong", "creature"),
            ("mob_rune_golem", "creature"),
            ("boss_five_peaks_demon", "creature"),
            ("mount_flying_sword", "mount"),
            ("mount_spirit_gourd", "mount"),
            ("mount_cloud_crane", "mount"),
            ("mount_jade_qilin", "mount"),
        ];
        for (id, cat) in targets {
            let res = render::physics_audit::audit_blueprint_3d_physics(id, cat, &assets_dir);
            assert!(res.checked, "3D physics gate must evaluate '{id}'");
            assert!(
                res.errors.is_empty(),
                "3D physics gate failed for '{id}': {:?}",
                res.errors
            );
        }

        // Verify per-cell sprite border detector catches severe edge clipping and passes clean frames
        let mut clean = render::RgbaImage::new(64, 64);
        clean.fill_rect(16, 16, 32, 32, [255, 255, 255, 255]);
        assert_eq!(render::physics_audit::audit_sheet_cell_borders(&clean, 64, 64).0, 0);

        let mut clipped = render::RgbaImage::new(64, 64);
        clipped.fill_rect(0, 0, 64, 64, [255, 255, 255, 255]);
        let (n_clip, worst) = render::physics_audit::audit_sheet_cell_borders(&clipped, 64, 64);
        assert_eq!(n_clip, 1);
        assert!(worst > 0.90);
    }

    #[test]
    fn test_console_http_api_routes() {
        let root = resolve_workspace_root();
        let state = Arc::new(Mutex::new(ConsoleState::new(&root)));
        let make_req = |method: &str, path: &str, body: &str| server::HttpRequest {
            method: method.to_string(),
            path: path.to_string(),
            query: String::new(),
            range: None,
            body: body.as_bytes().to_vec(),
        };

        let (st, _, b) = route_request(&make_req("GET", "/api/overview", ""), &state);
        assert_eq!(st, 200);
        let ov = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("overview json");
        assert!(ov.get_i64("total_blueprints", 0) >= 30);

        let (st, _, b) = route_request(&make_req("GET", "/api/assets", ""), &state);
        assert_eq!(st, 200);
        let al = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("assets json");
        assert!(al.get("assets").and_then(|v| v.as_seq()).map(|s| s.len()).unwrap_or(0) >= 30);

        let (st, _, b) = route_request(&make_req("GET", "/api/asset/hero_jianxiake", ""), &state);
        assert_eq!(st, 200);
        let a = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("asset json");
        assert!(a.get("ir").is_some());

        let (st, _, b) = route_request(&make_req("POST", "/api/cui", r#"{"command":"inspect hero_xuancaie"}"#), &state);
        assert_eq!(st, 200);
        let cr = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("cui json");
        assert!(cr.get_bool("ok", false));

        let (st, _, b) = route_request(&make_req("POST", "/api/validate", ""), &state);
        assert_eq!(st, 200);
        let vr = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("validate json");
        assert!(vr.get_bool("ok", false));

        // Verify POST /api/mutate: part scaling + symmetric L<->R mirroring + bone scaling
        let raw_yaml = std::fs::read_to_string(root.join("assets/characters/hero_jianxiake.yaml")).expect("read yaml");
        let mut req_val = core::data::Value::empty_map();
        req_val.insert("yaml", core::data::Value::Str(raw_yaml));
        req_val.insert("action", core::data::Value::Str("set_part_edit".into()));
        req_val.insert("part", core::data::Value::Str("pauldron_l".into()));
        req_val.insert("mirror", core::data::Value::Bool(true));
        let mut edit = core::data::Value::empty_map();
        edit.insert("scale", core::data::Value::Seq(vec![core::data::Value::Float(1.5), core::data::Value::Float(1.5), core::data::Value::Float(1.5)]));
        edit.insert("pos", core::data::Value::Seq(vec![core::data::Value::Float(0.05), core::data::Value::Float(0.02), core::data::Value::Float(0.0)]));
        req_val.insert("edit", edit);
        let (st, _, b) = route_request(&make_req("POST", "/api/mutate", &req_val.to_json_compact()), &state);
        assert_eq!(st, 200);
        let mr = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("mutate json");
        assert!(mr.get_bool("ok", false));
        let updated_yaml = mr.get_str("yaml", "");
        assert!(updated_yaml.contains("pauldron_l"), "Expected pauldron_l in updated YAML");
        assert!(updated_yaml.contains("pauldron_r"), "Expected mirrored pauldron_r in updated YAML");

        // Verify Audio Studio REST routes: /api/audio, /api/audio/<id>, /api/audio/note
        let (st, _, b) = route_request(&make_req("GET", "/api/audio", ""), &state);
        assert_eq!(st, 200);
        let aud_list = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("audio list json");
        assert!(aud_list.get("audio").and_then(|v| v.as_seq()).map(|s| s.len()).unwrap_or(0) >= 25);

        let (st, _, b) = route_request(&make_req("GET", "/api/audio/bgm_changan_city", ""), &state);
        assert_eq!(st, 200);
        let aud_one = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("audio detail json");
        assert_eq!(aud_one.get_str("id", ""), "bgm_changan_city");

        let (st, mime, b) = route_request(&make_req("POST", "/api/audio/note", r#"{"instrument":"guzheng","freq_hz":587.33}"#), &state);
        assert_eq!(st, 200);
        assert_eq!(mime, "audio/wav");
        assert_eq!(&b[0..4], b"RIFF");
    }

    #[test]
    fn test_part_edits_centroid_scaling_and_bone_edits() {
        let root = resolve_workspace_root();
        let (base_bp, _) = load_blueprint("hero_jianxiake", &root.join("assets")).expect("load");
        let base_model = compile_blueprint(&base_bp).expect("compile base");
        let base_crown = base_model.parts.iter().find(|p| p.name == "hair_cap").expect("hair_cap");
        let bbox = |verts: &[core::math3d::Vec3]| {
            let mut mn = [f32::INFINITY; 3];
            let mut mx = [f32::NEG_INFINITY; 3];
            for v in verts {
                mn[0] = mn[0].min(v.x); mn[1] = mn[1].min(v.y); mn[2] = mn[2].min(v.z);
                mx[0] = mx[0].max(v.x); mx[1] = mx[1].max(v.y); mx[2] = mx[2].max(v.z);
            }
            (mn, mx)
        };
        let (bmin0, bmax0) = bbox(&base_crown.vertices);
        let c0 = [(bmin0[0] + bmax0[0]) * 0.5, (bmin0[1] + bmax0[1]) * 0.5, (bmin0[2] + bmax0[2]) * 0.5];
        let w0 = bmax0[0] - bmin0[0];

        let mut mod_bp = base_bp.clone();
        mod_bp.set_path("part_edits.hair_cap.scale", core::data::Value::Float(2.0)).unwrap();
        mod_bp.set_path("part_edits.plain_hair_tie.hidden", core::data::Value::Bool(true)).unwrap();
        mod_bp.set_path("bone_edits.weapon_r.scale", core::data::Value::Float(1.4)).unwrap();

        let mod_model = compile_blueprint(&mod_bp).expect("compile mod");
        let mod_crown = mod_model.parts.iter().find(|p| p.name == "hair_cap").expect("mod hair_cap");
        let (bmin1, bmax1) = bbox(&mod_crown.vertices);
        let c1 = [(bmin1[0] + bmax1[0]) * 0.5, (bmin1[1] + bmax1[1]) * 0.5, (bmin1[2] + bmax1[2]) * 0.5];
        let w1 = bmax1[0] - bmin1[0];

        // Width doubled cleanly IN-PLACE around the hair_top's own centroid!
        assert!((w1 - w0 * 2.0).abs() < 1e-4, "Expected 2x width: {w0} -> {w1}");
        assert!((c1[0] - c0[0]).abs() < 1e-4 && (c1[1] - c0[1]).abs() < 1e-4 && (c1[2] - c0[2]).abs() < 1e-4, "Centroid drifted!");
        // Hidden part moved out of render parts into hidden_parts
        assert!(mod_model.parts.iter().all(|p| p.name != "plain_hair_tie"));
        assert!(mod_model.hidden_parts.iter().any(|(n, _)| n == "plain_hair_tie"));
        // Bone rest_scale updated
        assert!((mod_model.bones.get("weapon_r").unwrap().rest_scale[0] - 1.4).abs() < 1e-4);
    }

    #[test]
    fn test_sha256_and_incremental_build_cache() {
        // FIPS 180-4 standard SHA-256 test vector for "abc"
        assert_eq!(
            core::cache::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");
        let tmp_dist = std::env::temp_dir().join("xianforge_cache_test");
        let _ = std::fs::remove_dir_all(&tmp_dist);
        std::fs::create_dir_all(&tmp_dist).unwrap();

        let manifest = tmp_dist.join("mini_batch.yaml");
        std::fs::write(&manifest, "defaults:\n  ssaa: 1\n  export_3d: false\nassets:\n  - asset: item_gold_ingot\n    frame_size: 64\n  - asset: item_huanhun_gourd\n    frame_size: 64\n").unwrap();

        // Pass 1: cold build -> 2 rebuilt, 0 cached
        let b1 = cui::run_batch_manifest(&manifest, &assets_dir, &tmp_dist, false, |_, _, _| {}).expect("batch 1");
        assert_eq!(b1.rebuilt, 2);
        assert_eq!(b1.cached, 0);

        // Pass 2: incremental cache hit -> 0 rebuilt, 2 cached, blazing fast!
        let b2 = cui::run_batch_manifest(&manifest, &assets_dir, &tmp_dist, false, |_, _, _| {}).expect("batch 2");
        assert_eq!(b2.rebuilt, 0);
        assert_eq!(b2.cached, 2);
        assert!(b2.duration_ms < 500, "Incremental cache hit should be < 500ms, got {}ms", b2.duration_ms);

        // Pass 3: force rebuild -> 2 rebuilt, 0 cached
        let b3 = cui::run_batch_manifest(&manifest, &assets_dir, &tmp_dist, true, |_, _, _| {}).expect("batch 3");
        assert_eq!(b3.rebuilt, 2);
        assert_eq!(b3.cached, 0);

        // Verify assets_manifest.json + game-client export-pack + SHA256SUMS.txt
        let (mp, mval) = render::manifest::generate_assets_manifest(&tmp_dist).expect("manifest");
        assert!(mp.is_file());
        assert_eq!(mval.get_path("counts.visual").and_then(|v| v.as_i64()), Some(2));
        let pack_out = tmp_dist.join("pack_out");
        let summary = render::manifest::export_engine_pack(&tmp_dist, &pack_out, "game-client", false).expect("export pack");
        assert_eq!(summary.visual_count, 2);
        assert!(summary.manifest_path.is_file());
        assert!(summary.checksums_path.is_file());
        assert!(pack_out.join("item_gold_ingot/atlas.json").is_file());
        let sums = std::fs::read_to_string(&summary.checksums_path).unwrap();
        assert!(sums.contains("assets_manifest.json"));
        let _ = std::fs::remove_dir_all(&tmp_dist);
    }

    #[test]
    fn test_audio_instruments_bgm_loop_and_sfx_wav() {
        use crate::audio::{
            build_audio_asset, encode_wav_stereo, render_instrument_note, scaffold_audio_blueprint,
            synthesize_audio_blueprint, validate_audio_blueprint, NoteParams, ALL_INSTRUMENTS,
        };

        // 1. Verify all 12 pure-Rust physical-modeling Guofeng instruments produce clean, non-silent finite waveforms
        for (idx, &inst) in ALL_INSTRUMENTS.iter().enumerate() {
            let buf = render_instrument_note(
                inst,
                NoteParams {
                    freq_hz: 440.0,
                    duration_sec: 0.35,
                    velocity: 0.85,
                    brightness: 0.72,
                    vibrato: 0.5,
                    seed: 100 + idx as u64,
                },
            );
            assert!(buf.len() > 8000, "Instrument {inst} returned too few samples");
            let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
            assert!(peak > 0.02 && peak.is_finite(), "Instrument {inst} silent or NaN: peak={peak}");
        }

        // 2. Verify declarative BGM scaffolding, validation, seamless loop wrap-around, Peak < -0.5 dBFS & RIFF/WAVE header
        let bgm_bp = scaffold_audio_blueprint("bgm", "test_bgm", "测试曲", Some("pentatonic_gong"), Some(96.0)).unwrap();
        assert!(validate_audio_blueprint(&bgm_bp).is_empty());
        let bgm_buf = synthesize_audio_blueprint(&bgm_bp, 0).unwrap();
        assert!(bgm_buf.duration_sec() > 15.0, "8 bars at 96 BPM should be 20s");
        assert!(bgm_buf.peak_db < -0.5 && bgm_buf.peak_db > -12.0, "Unexpected peak_db={}", bgm_buf.peak_db);
        assert!(bgm_buf.loop_seam_diff < 0.08, "Seamless loop seam discontinuity too large: {}", bgm_buf.loop_seam_diff);
        let wav = encode_wav_stereo(&bgm_buf);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");

        // 3. Verify declarative SFX build with 3 deterministic seed variants & audio.json export
        let sfx_bp = scaffold_audio_blueprint("sfx", "test_sfx", "测试音效", None, None).unwrap();
        assert!(validate_audio_blueprint(&sfx_bp).is_empty());
        let tmp_dist = std::env::temp_dir().join("xianforge_audio_test");
        let _ = std::fs::remove_dir_all(&tmp_dist);
        let rep = build_audio_asset(&sfx_bp, &tmp_dist, 3).unwrap();
        assert_eq!(rep.variants.len(), 2);
        assert!(tmp_dist.join("audio/test_sfx/test_sfx.wav").is_file());
        assert!(tmp_dist.join("audio/test_sfx/test_sfx_v1.wav").is_file());
        assert!(tmp_dist.join("audio/test_sfx/test_sfx_v2.wav").is_file());
        assert!(tmp_dist.join("audio/test_sfx/audio.json").is_file());
        let _ = std::fs::remove_dir_all(&tmp_dist);
    }

    #[test]
    fn test_external_obj_glb_import_and_character_maker_set_fields() {
        use crate::render::glb::export_obj;

        let root = resolve_workspace_root();
        let assets_dir = root.join("assets");
        let (bp, _) = load_blueprint("item_donghuang_bell", &assets_dir).expect("load bell");
        let model = compile_blueprint(&bp).expect("compile bell");

        // Export both .glb and .obj to temp dir, then re-import BOTH through builders::external!
        let tmp_dir = std::env::temp_dir().join("xianforge_ext_import_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let glb_p = tmp_dir.join("bell.glb");
        let obj_p = tmp_dir.join("bell.obj");
        export_glb(&model, &glb_p, None, 0).expect("export glb");
        export_obj(&model, &obj_p, None, 0).expect("export obj");

        for (tag, mesh_p) in [("glb", &glb_p), ("obj", &obj_p)] {
            let mut ext_bp = core::data::Value::empty_map();
            ext_bp.insert("id", core::data::Value::Str(format!("ext_bell_{tag}")));
            ext_bp.insert("name", core::data::Value::Str(format!("导入测试_{tag}")));
            ext_bp.insert("category", core::data::Value::Str("external".into()));
            let mut em = core::data::Value::empty_map();
            em.insert("path", core::data::Value::Str(mesh_p.to_string_lossy().into_owned()));
            em.insert("target_height", core::data::Value::Float(1.2));
            em.insert("shader", core::data::Value::Str("jade".into()));
            em.insert("color", core::data::Value::Str("#5EEAD4".into()));
            ext_bp.insert("external_mesh", em);

            let imported = compile_blueprint(&ext_bp).expect("compile imported mesh");
            assert!(imported.triangle_count() > 200, "Too few tris for {tag}");
            let framing = compute_camera_framing(&imported, 24.0);
            let img = render_model_frame(
                &imported,
                Some("idle"),
                0,
                framing,
                RenderOptions { width: 96, height: 96, yaw_deg: 20.0, pitch_deg: 24.0, ssaa: 1, outline_px: 1.0, shadow: true, bloom: true },
            );
            assert!(img.non_transparent_pixels() > 350, "Imported {tag} rendered empty");
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);

        // Verify Character Maker `set_fields` via /api/mutate
        let state = Arc::new(Mutex::new(ConsoleState::new(&root)));
        let raw_yaml = std::fs::read_to_string(root.join("assets/characters/hero_jianxiake.yaml")).expect("read");
        let mut req_v = core::data::Value::empty_map();
        req_v.insert("yaml", core::data::Value::Str(raw_yaml));
        req_v.insert("action", core::data::Value::Str("set_fields".into()));
        let mut fields = core::data::Value::empty_map();
        fields.insert("appearance.hair_style", core::data::Value::Str("taoist_bun".into()));
        fields.insert("weapon.type", core::data::Value::Str("whisk".into()));
        fields.insert("proportions.head_scale", core::data::Value::Float(1.08));
        req_v.insert("fields", fields);
        let req = server::HttpRequest {
            method: "POST".into(),
            path: "/api/mutate".into(),
            query: String::new(),
            range: None,
            body: req_v.to_json_compact().into_bytes(),
        };
        let (st, _, b) = route_request(&req, &state);
        assert_eq!(st, 200);
        let mr = core::data::parse_json(&String::from_utf8_lossy(&b)).expect("mutate");
        assert!(mr.get_bool("ok", false));
        let y = mr.get_str("yaml", "");
        assert!(y.contains("taoist_bun") && y.contains("whisk"));
    }

    #[test]
    fn test_ui_kit_and_dual_modal_audit_gate() {
        let tmp_dist = std::env::temp_dir().join("xianforge_ui_audit_test");
        let _ = std::fs::remove_dir_all(&tmp_dist);
        std::fs::create_dir_all(&tmp_dist).unwrap();

        let ui_rep = render::ui_gen::build_xianmeng_ui_kit(&tmp_dist).expect("build ui kit");
        assert!(ui_rep.files.len() >= 20, "Expected >= 20 UI kit files, got {}", ui_rep.files.len());
        assert!(ui_rep.slices_path.is_file());

        let sfx_bp = audio::scaffold_audio_blueprint("sfx", "audit_sfx", "质检音效", None, None).unwrap();
        audio::build_audio_asset(&sfx_bp, &tmp_dist, 1).expect("build sfx");

        let audit_rep = render::audit::run_full_quality_audit(&tmp_dist).expect("audit");
        assert!(audit_rep.ok, "Audit failed: {:?}", audit_rep.items);
        assert_eq!(audit_rep.visual_passed, 1);
        assert_eq!(audit_rep.audio_passed, 1);
        assert!(audit_rep.report_path.is_file());
        let _ = std::fs::remove_dir_all(&tmp_dist);
    }

    #[test]
    fn test_map_walkability_grid_pathfinding_and_export() {
        let mut m = maps::scaffold_map("test_map", "测试地图", 12, 10, "safe", 1, "bgm_changan_city");
        m.markers[0].x = 2; // move spawn to west side of the water wall
        // Paint a vertical non-walkable wall (x=6, y=1..7) with a single walkable doorway at (6, 8)
        for y in 1..8 {
            m.tiles[y][6] = 6; // water
            m.walkable[y][6] = 0; // blocked!
        }
        m.walkable[8][6] = 1; // walkable bridge!
        let conn = maps::analyze_map_connectivity(&m);
        assert!(conn.errors.is_empty(), "Connectivity errors: {:?}", conn.errors);
        assert!(conn.blocked_cells > 30);
        assert!(conn.walkable_cells > 40);

        // Verify pathfinding goes AROUND the blocked wall through the bridge (6, 8)!
        let path = maps::find_walkable_path(&m, (2, 2), (9, 2)).expect("path should exist");
        assert!(path.iter().all(|&(x, y)| m.is_walkable(x, y)), "Path stepped on a blocked cell!");
        assert!(path.contains(&(6, 8)), "Expected path to cross walkable bridge (6,8)");

        // Block the bridge too -> path must become None!
        m.walkable[8][6] = 0;
        assert!(maps::find_walkable_path(&m, (2, 2), (9, 2)).is_none());

        // Re-open bridge and test PNG/JSON export + audit
        m.walkable[8][6] = 1;
        let tmp_dist = std::env::temp_dir().join("xianforge_map_test");
        let _ = std::fs::remove_dir_all(&tmp_dist);
        std::fs::create_dir_all(&tmp_dist).unwrap();
        let rep = maps::build_map_asset(&m, &tmp_dist).expect("build map");
        assert!(rep.out_dir.join("map.json").is_file());
        assert!(rep.out_dir.join("preview.png").is_file());
        assert!(rep.out_dir.join("minimap.png").is_file());
        assert!(rep.out_dir.join("collision.png").is_file());
        let audit = render::audit::run_full_quality_audit(&tmp_dist).expect("audit");
        assert!(audit.ok && audit.map_passed == 1);
        let _ = std::fs::remove_dir_all(&tmp_dist);

        // Verify RFC 7233 byte-range parsing for browser <audio> 206 Partial Content streaming
        assert_eq!(server::parse_byte_range("bytes=0-1", 1000), Some((0, 1)));
        assert_eq!(server::parse_byte_range("bytes=0-", 1000), Some((0, 999)));
        assert_eq!(server::parse_byte_range("bytes=44-500", 1000), Some((44, 500)));
        assert_eq!(server::parse_byte_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(server::parse_byte_range("bytes=1500-", 1000), None);
    }
}
