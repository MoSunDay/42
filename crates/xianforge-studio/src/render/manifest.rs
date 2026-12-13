//! Engine-Ready Asset Manifest (`dist/assets_manifest.json`) & Standard Game-Client Pack Exporter
//! tailored 1-to-1 for `仙盟斩道` (`crates/game-client`'s `XianForgeAssetLoader`), Godot, Unity & Web.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::cache::sha256_file;
use crate::core::data::{parse_json, Value};

pub const TARGET_GAME_PROJECT_ID: &str = "pg-01M9DKP9PDQMYSG5W91CRGJCW4";

#[derive(Debug, Clone)]
pub struct ExportPackSummary {
    pub target: String,
    pub out_dir: PathBuf,
    pub visual_count: usize,
    pub audio_count: usize,
    pub copied_files: usize,
    pub total_bytes: u64,
    pub manifest_path: PathBuf,
    pub checksums_path: PathBuf,
}

impl ExportPackSummary {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("target", Value::Str(self.target.clone()));
        m.insert("out_dir", Value::Str(self.out_dir.to_string_lossy().into_owned()));
        m.insert("visual_count", Value::Int(self.visual_count as i64));
        m.insert("audio_count", Value::Int(self.audio_count as i64));
        m.insert("copied_files", Value::Int(self.copied_files as i64));
        m.insert("total_bytes", Value::Int(self.total_bytes as i64));
        m.insert("manifest_path", Value::Str(self.manifest_path.to_string_lossy().into_owned()));
        m.insert("checksums_path", Value::Str(self.checksums_path.to_string_lossy().into_owned()));
        m
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Scan `dist_root` (visual asset folders + `audio/` folders) and write `dist/assets_manifest.json`.
pub fn generate_assets_manifest(dist_root: &Path) -> Result<(PathBuf, Value), String> {
    fs::create_dir_all(dist_root).map_err(|e| format!("mkdir {}: {e}", dist_root.display()))?;
    let mut visual_map = Value::empty_map();
    let mut visual_count = 0usize;

    let mut dirs: Vec<PathBuf> = fs::read_dir(dist_root)
        .map_err(|e| format!("read_dir {}: {e}", dist_root.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();

    for dir in dirs {
        let fname = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "audio" || fname == "maps" || fname.starts_with('.') || fname == "export_packs" {
            continue;
        }
        let atlas_p = dir.join("atlas.json");
        let Ok(txt) = fs::read_to_string(&atlas_p) else { continue; };
        let Ok(atlas) = parse_json(&txt) else { continue; };
        let aid = atlas.get_str("asset_id", fname);
        if aid.is_empty() {
            continue;
        }

        let mut entry = Value::empty_map();
        entry.insert("asset_id", Value::Str(aid.clone()));
        entry.insert("name", Value::Str(atlas.get_str("name", &aid)));
        entry.insert("category", Value::Str(atlas.get_str("category", "item")));
        entry.insert("rarity", Value::Str(atlas.get_str("rarity", "rare")));
        entry.insert("frame_size", Value::Int(atlas.get_i64("frame_size", 160)));
        entry.insert("pitch_deg", Value::Float(atlas.get_f32("pitch_deg", 25.0) as f64));
        entry.insert("atlas", Value::Str(format!("{aid}/atlas.json")));
        if let Ok(h) = sha256_file(&atlas_p) {
            entry.insert("sha256_atlas", Value::Str(h));
        }
        if dir.join("preview.png").is_file() {
            entry.insert("preview", Value::Str(format!("{aid}/preview.png")));
        }
        if dir.join("portrait_256.png").is_file() {
            entry.insert("portrait_256", Value::Str(format!("{aid}/portrait_256.png")));
        }
        if dir.join("portrait_128.png").is_file() {
            entry.insert("portrait_128", Value::Str(format!("{aid}/portrait_128.png")));
        }
        if dir.join("icon_128.png").is_file() {
            entry.insert("icon_128", Value::Str(format!("{aid}/icon_128.png")));
        }
        if dir.join("icon_64.png").is_file() {
            entry.insert("icon_64", Value::Str(format!("{aid}/icon_64.png")));
        }
        if dir.join(format!("{aid}.glb")).is_file() {
            entry.insert("glb", Value::Str(format!("{aid}/{aid}.glb")));
        }
        if dir.join("ui_slices.json").is_file() {
            entry.insert("ui_slices", Value::Str(format!("{aid}/ui_slices.json")));
        }

        // Prefix animation sheet paths cleanly so game-client can load straight from manifest root!
        let mut anims_out = Value::empty_map();
        if let Some(amap) = atlas.get("animations").and_then(|v| v.as_map()) {
            for (aname, av) in amap {
                let mut a2 = av.clone();
                let sh = av.get_str("sheet", "");
                if !sh.is_empty() && !sh.contains('/') {
                    a2.insert("sheet", Value::Str(format!("{aid}/{sh}")));
                }
                anims_out.insert(aname.clone(), a2);
            }
        }
        entry.insert("animations", anims_out);
        if let Some(st) = atlas.get("stats") {
            entry.insert("stats", st.clone());
        }

        visual_map.insert(aid, entry);
        visual_count += 1;
    }

    // Also index declarative audio outputs in `dist/audio/<audio_id>/audio.json`!
    let mut audio_map = Value::empty_map();
    let mut audio_count = 0usize;
    let audio_root = dist_root.join("audio");
    if audio_root.is_dir() {
        let mut adirs: Vec<PathBuf> = fs::read_dir(&audio_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        adirs.sort();
        for adir in adirs {
            let meta_p = adir.join("audio.json");
            let Ok(txt) = fs::read_to_string(&meta_p) else { continue; };
            let Ok(meta) = parse_json(&txt) else { continue; };
            let aid = meta.get_str("audio_id", "");
            if aid.is_empty() {
                continue;
            }
            let mut aentry = meta.clone();
            aentry.insert("meta", Value::Str(format!("audio/{aid}/audio.json")));
            let wav = meta.get_str("wav", &format!("{aid}.wav"));
            if !wav.contains('/') {
                aentry.insert("wav", Value::Str(format!("audio/{aid}/{wav}")));
            }
            if let Ok(h) = sha256_file(&adir.join(&wav)) {
                aentry.insert("sha256_wav", Value::Str(h));
            }
            audio_map.insert(aid, aentry);
            audio_count += 1;
        }
    }

    // Also index 2.5D tile & walkability maps in `dist/maps/<map_id>/map.json`!
    let mut map_entries = Value::empty_map();
    let mut map_count = 0usize;
    let maps_root = dist_root.join("maps");
    if maps_root.is_dir() {
        let mut mdirs: Vec<PathBuf> = fs::read_dir(&maps_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        mdirs.sort();
        for mdir in mdirs {
            let mp = mdir.join("map.json");
            let Ok(txt) = fs::read_to_string(&mp) else { continue; };
            let Ok(meta) = parse_json(&txt) else { continue; };
            let mid = meta.get_str("map_id", &meta.get_str("id", ""));
            if mid.is_empty() {
                continue;
            }
            let mut me = Value::empty_map();
            me.insert("map_id", Value::Str(mid.clone()));
            me.insert("name", Value::Str(meta.get_str("name", &mid)));
            me.insert("zone_type", Value::Str(meta.get_str("zone_type", "safe")));
            me.insert("bgm", Value::Str(meta.get_str("bgm", "")));
            me.insert("width", Value::Int(meta.get_i64("width", 0)));
            me.insert("height", Value::Int(meta.get_i64("height", 0)));
            me.insert("map_json", Value::Str(format!("maps/{mid}/map.json")));
            me.insert("preview", Value::Str(format!("maps/{mid}/preview.png")));
            me.insert("collision", Value::Str(format!("maps/{mid}/collision.png")));
            if let Ok(h) = sha256_file(&mp) {
                me.insert("sha256_map", Value::Str(h));
            }
            map_entries.insert(mid, me);
            map_count += 1;
        }
    }

    let mut counts = Value::empty_map();
    counts.insert("visual", Value::Int(visual_count as i64));
    counts.insert("audio", Value::Int(audio_count as i64));
    counts.insert("maps", Value::Int(map_count as i64));
    counts.insert("total", Value::Int((visual_count + audio_count + map_count) as i64));

    let mut manifest = Value::empty_map();
    manifest.insert("schema_version", Value::Str("1.0".into()));
    manifest.insert("generator", Value::Str("XianForge Pure Rust Engine 2.0".into()));
    manifest.insert("target_project", Value::Str(TARGET_GAME_PROJECT_ID.into()));
    manifest.insert("generated_unix", Value::Int(now_unix() as i64));
    manifest.insert("counts", counts);
    manifest.insert("visual_assets", visual_map);
    manifest.insert("audio_assets", audio_map);
    manifest.insert("map_assets", map_entries);

    let out_path = dist_root.join("assets_manifest.json");
    fs::write(&out_path, manifest.to_json_pretty() + "\n").map_err(|e| e.to_string())?;
    Ok((out_path, manifest))
}

/// Export a clean, self-contained, engine-ready runtime asset pack with `assets_manifest.json` & `SHA256SUMS.txt`.
pub fn export_engine_pack(
    dist_root: &Path,
    out_dir: &Path,
    target: &str,
    include_3d: bool,
) -> Result<ExportPackSummary, String> {
    let (_, manifest) = generate_assets_manifest(dist_root)?;
    if out_dir.exists() {
        fs::remove_dir_all(out_dir).map_err(|e| format!("clean {}: {e}", out_dir.display()))?;
    }
    fs::create_dir_all(out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let mut copied_files = 0usize;
    let mut total_bytes = 0u64;
    let mut checksum_lines: Vec<String> = Vec::new();

    let mut copy_rel = |rel_src: &str, rel_dst: &str| -> Result<(), String> {
        let src = dist_root.join(rel_src);
        if !src.is_file() {
            return Ok(());
        }
        let dst = out_dir.join(rel_dst);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let bytes = fs::copy(&src, &dst).map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
        let hash = sha256_file(&dst)?;
        checksum_lines.push(format!("{hash}  {rel_dst}"));
        copied_files += 1;
        total_bytes += bytes;
        Ok(())
    };

    // Copy runtime visual assets (sprites, atlas, portraits, icons, optional .glb; skip bulky dev preview GIFs & contact sheets)
    let mut visual_count = 0usize;
    if let Some(vmap) = manifest.get("visual_assets").and_then(|v| v.as_map()) {
        for (aid, entry) in vmap {
            visual_count += 1;
            copy_rel(&format!("{aid}/atlas.json"), &format!("{aid}/atlas.json"))?;
            copy_rel(&format!("{aid}/preview.png"), &format!("{aid}/preview.png"))?;
            copy_rel(&format!("{aid}/portrait_256.png"), &format!("{aid}/portrait_256.png"))?;
            copy_rel(&format!("{aid}/portrait_128.png"), &format!("{aid}/portrait_128.png"))?;
            copy_rel(&format!("{aid}/icon_128.png"), &format!("{aid}/icon_128.png"))?;
            copy_rel(&format!("{aid}/icon_64.png"), &format!("{aid}/icon_64.png"))?;
            copy_rel(&format!("{aid}/ui_slices.json"), &format!("{aid}/ui_slices.json"))?;
            // Copy all individual UI kit PNGs when exporting a `ui` asset folder
            if entry.get_str("category", "") == "ui" {
                let ui_dir = dist_root.join(aid);
                if let Ok(rd) = fs::read_dir(&ui_dir) {
                    let mut pfiles: Vec<String> = rd
                        .flatten()
                        .filter_map(|e| e.file_name().into_string().ok())
                        .filter(|n| n.ends_with(".png") && n != "preview.png")
                        .collect();
                    pfiles.sort();
                    for pf in pfiles {
                        copy_rel(&format!("{aid}/{pf}"), &format!("{aid}/{pf}"))?;
                    }
                }
            }
            if include_3d || target == "godot" || target == "unity" {
                copy_rel(&format!("{aid}/{aid}.glb"), &format!("{aid}/{aid}.glb"))?;
            }
            if let Some(amap) = entry.get("animations").and_then(|v| v.as_map()) {
                for (_, av) in amap {
                    let sh = av.get_str("sheet", "");
                    if !sh.is_empty() {
                        copy_rel(&sh, &sh)?;
                    }
                }
            }
        }
    }

    // Copy audio assets
    let mut audio_count = 0usize;
    if let Some(amap) = manifest.get("audio_assets").and_then(|v| v.as_map()) {
        for (aid, entry) in amap {
            audio_count += 1;
            copy_rel(&format!("audio/{aid}/audio.json"), &format!("audio/{aid}/audio.json"))?;
            let wav = entry.get_str("wav", "");
            if !wav.is_empty() {
                copy_rel(&wav, &wav)?;
            }
            if let Some(vars) = entry.get("variants").and_then(|v| v.as_seq()) {
                for vv in vars {
                    if let Some(vp) = vv.as_str() {
                        let rel = if vp.contains('/') { vp.to_string() } else { format!("audio/{aid}/{vp}") };
                        copy_rel(&rel, &rel)?;
                    }
                }
            }
        }
    }

    // Copy 2.5D tile & walkability map packages
    if let Some(mmap) = manifest.get("map_assets").and_then(|v| v.as_map()) {
        for (mid, _) in mmap {
            copy_rel(&format!("maps/{mid}/map.json"), &format!("maps/{mid}/map.json"))?;
            copy_rel(&format!("maps/{mid}/preview.png"), &format!("maps/{mid}/preview.png"))?;
            copy_rel(&format!("maps/{mid}/collision.png"), &format!("maps/{mid}/collision.png"))?;
        }
    }

    // Write target-tagged manifest inside the exported pack
    let mut pack_manifest = manifest;
    pack_manifest.insert("export_profile", Value::Str(target.to_string()));
    let manifest_path = out_dir.join("assets_manifest.json");
    let m_bytes = (pack_manifest.to_json_pretty() + "\n").into_bytes();
    fs::write(&manifest_path, &m_bytes).map_err(|e| e.to_string())?;
    total_bytes += m_bytes.len() as u64;
    copied_files += 1;
    checksum_lines.push(format!("{}  assets_manifest.json", sha256_file(&manifest_path)?));

    // Target-specific engine hint config (e.g. Godot `xianforge_pack.cfg` or game-client README)
    if target == "game-client" {
        let readme = format!(
            "# XianForge -> 仙盟斩道 (game-client) Standard Asset Pack\n\n- Target Project: `{TARGET_GAME_PROJECT_ID}`\n- Visual Assets : {visual_count}\n- Audio Assets  : {audio_count}\n- Loader Entry  : `assets_manifest.json`\n- Integrity     : `SHA256SUMS.txt`\n"
        );
        let rp = out_dir.join("PACK_README.md");
        fs::write(&rp, readme).map_err(|e| e.to_string())?;
        copied_files += 1;
    }

    checksum_lines.sort();
    let checksums_path = out_dir.join("SHA256SUMS.txt");
    fs::write(&checksums_path, checksum_lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    copied_files += 1;

    Ok(ExportPackSummary {
        target: target.to_string(),
        out_dir: out_dir.to_path_buf(),
        visual_count,
        audio_count,
        copied_files,
        total_bytes,
        manifest_path,
        checksums_path,
    })
}
