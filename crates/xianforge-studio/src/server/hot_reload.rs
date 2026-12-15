//! Lightweight Declarative Blueprint Watcher, Dependency Cascade & Strict Graph Validator.
//!
//! Tracks `assets/**/*.yaml` using pure `(size, mtime, fnv64)` fingerprints (zero external OS-watcher
//! crate bloat), classifies edits into 6 declarative domains, cascades dependent UI/Material assets,
//! emits structured line-number diagnostics on invalid YAML without crashing, and serves SSE / JSON
//! incremental hot-reload events to Studio & dev `game-client`.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use xianforge_core::{
    compile_mesh_graph_yaml, parse_biome_theme_yaml, parse_material_library_yaml,
    parse_ui_blueprint_yaml, parse_ui_skin_graph_yaml, parse_ui_tokens_yaml,
    parse_vfx_graph_blueprint, parse_yaml, resolve_material_blueprint, validate_material_graph,
    validate_ui_blueprint, validate_ui_skin_graph, validate_vfx_graph, Value,
};

use crate::builders::compile_blueprint;
use crate::core::blueprint::resolve_inline_blueprint;

const MAX_EVENT_RING: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotReloadDomain {
    UiTokens,
    UiSkin,
    MaterialLibrary,
    BiomeTheme,
    VfxGraph,
    VisualBlueprint,
}

impl HotReloadDomain {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UiTokens => "ui_tokens",
            Self::UiSkin => "ui_skin",
            Self::MaterialLibrary => "material_library",
            Self::BiomeTheme => "biome_theme",
            Self::VfxGraph => "vfx_graph",
            Self::VisualBlueprint => "visual_blueprint",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HotReloadEvent {
    pub seq: u64,
    pub ok: bool,
    pub domain: HotReloadDomain,
    pub id: String,
    pub rel_path: String,
    pub cascaded_ids: Vec<String>,
    pub yaml: Option<String>,
    pub error_line: Option<usize>,
    pub error_message: Option<String>,
    pub elapsed_ms: u64,
}

impl HotReloadEvent {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("seq", Value::Int(self.seq as i64));
        m.insert("ok", Value::Bool(self.ok));
        m.insert("domain", Value::Str(self.domain.as_str().into()));
        m.insert("id", Value::Str(self.id.clone()));
        m.insert("rel_path", Value::Str(self.rel_path.clone()));
        m.insert("cascaded_ids", Value::Seq(self.cascaded_ids.iter().cloned().map(Value::Str).collect()));
        if let Some(y) = &self.yaml {
            m.insert("yaml", Value::Str(y.clone()));
        }
        if let Some(ln) = self.error_line {
            m.insert("error_line", Value::Int(ln as i64));
        }
        if let Some(err) = &self.error_message {
            m.insert("error", Value::Str(err.clone()));
        }
        m.insert("elapsed_ms", Value::Int(self.elapsed_ms as i64));
        m
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    mtime_ns: u128,
    hash64: u64,
}

/// Pure FNV-1a 64-bit content hash for deterministic sub-millisecond change detection.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Extract 1-based error line from parser message or by locating quoted token/key in YAML source.
pub fn locate_error_line(yaml: &str, msg: &str) -> Option<usize> {
    let lower = msg.to_ascii_lowercase();
    for needle in ["line ", "at line ", "行 "] {
        if let Some(idx) = lower.find(needle) {
            let digits: String = msg[idx + needle.len()..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<usize>() { return Some(n); }
        }
    }
    if let Some((_, rest)) = msg.split_once('\'') {
        if let Some((tok, _)) = rest.split_once('\'') {
            if !tok.is_empty() {
                if let Some((idx, _)) = yaml.lines().enumerate().find(|(_, l)| l.contains(tok)) {
                    return Some(idx + 1);
                }
            }
        }
    }
    None
}

/// Classify a relative path under `assets/` into its declarative hot-reload domain.
pub fn classify_asset_yaml_path(rel_path: &str) -> HotReloadDomain {
    let norm = rel_path.replace('\\', "/");
    if norm.ends_with("ui/tokens.yaml") || norm == "tokens.yaml" {
        HotReloadDomain::UiTokens
    } else if norm.starts_with("ui/") || norm.contains("/ui/") {
        HotReloadDomain::UiSkin
    } else if norm.starts_with("materials/") || norm.contains("/materials/") {
        HotReloadDomain::MaterialLibrary
    } else if norm.contains("biome_themes/") {
        HotReloadDomain::BiomeTheme
    } else if norm.starts_with("vfx/") || norm.contains("/vfx/") {
        HotReloadDomain::VfxGraph
    } else {
        HotReloadDomain::VisualBlueprint
    }
}

fn collect_yaml_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("yaml") {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
}

/// Validate a single YAML document for its classified domain and compute cascaded asset IDs.
pub fn validate_and_cascade_yaml(
    assets_dir: &Path,
    rel_path: &str,
    yaml: &str,
) -> Result<(HotReloadDomain, String, Vec<String>), String> {
    let domain = classify_asset_yaml_path(rel_path);
    let stem = Path::new(rel_path).file_stem().and_then(|s| s.to_str()).unwrap_or("unnamed").to_string();

    match domain {
        HotReloadDomain::UiTokens => {
            let _tokens = parse_ui_tokens_yaml(yaml)?;
            // Cascade all UI skins under assets/ui/skins/ and assets/ui/
            let mut files = Vec::new();
            collect_yaml_files(assets_dir, &assets_dir.join("ui"), &mut files);
            let cascaded: Vec<String> = files
                .into_iter()
                .filter(|(r, _)| !r.ends_with("tokens.yaml"))
                .filter_map(|(_, p)| p.file_stem().and_then(|s| s.to_str()).map(str::to_string))
                .collect();
            Ok((domain, "ui_tokens".into(), cascaded))
        }
        HotReloadDomain::UiSkin => {
            let val = parse_yaml(yaml)?;
            let id = val.get_str("id", &stem);
            if rel_path.contains("ui/skins/") || val.get("layers").is_some() || val.get("ui").and_then(|u| u.get("layers")).is_some() {
                let skin = parse_ui_skin_graph_yaml(yaml, None)?;
                let errs = validate_ui_skin_graph(&skin);
                if !errs.is_empty() { return Err(errs.join("; ")); }
            } else {
                let bp = parse_ui_blueprint_yaml(yaml)?;
                let errs = validate_ui_blueprint(&bp);
                if !errs.is_empty() { return Err(errs.join("; ")); }
            }
            Ok((domain, id, vec![]))
        }
        HotReloadDomain::MaterialLibrary => {
            let lib = parse_material_library_yaml(yaml)?;
            let mut cascaded = Vec::with_capacity(lib.len());
            for mat_id in lib.keys() {
                let resolved = resolve_material_blueprint(&lib, mat_id)?;
                validate_material_graph(&resolved)?;
                cascaded.push(mat_id.clone());
            }
            Ok((domain, stem, cascaded))
        }
        HotReloadDomain::BiomeTheme => {
            let theme = parse_biome_theme_yaml(yaml, None)?;
            Ok((domain, theme.id, vec![theme.map_id]))
        }
        HotReloadDomain::VfxGraph => {
            let val = parse_yaml(yaml)?;
            let id = val.get_str("id", &stem);
            if let Some(graph) = parse_vfx_graph_blueprint(&val)? {
                validate_vfx_graph(&graph)?;
            } else {
                let resolved = resolve_inline_blueprint(&val, assets_dir)?;
                let _ = compile_blueprint(&resolved)?;
            }
            Ok((domain, id, vec![]))
        }
        HotReloadDomain::VisualBlueprint => {
            let val = parse_yaml(yaml)?;
            let id = val.get_str("id", &stem);
            if val.get("mesh_graph").is_some() {
                let _ = compile_mesh_graph_yaml(yaml)?;
            } else if val.get_str("category", "") != "audio" {
                let resolved = resolve_inline_blueprint(&val, assets_dir)?;
                let _ = compile_blueprint(&resolved)?;
            }
            Ok((domain, id, vec![]))
        }
    }
}

/// Strict repository-wide declarative graph validator powering `xianforge validate --strict-graphs`.
pub fn validate_all_declarative_graphs(assets_dir: &Path) -> (usize, Vec<String>, Value) {
    let mut files = Vec::new();
    for sub in ["materials", "ui", "maps/biome_themes", "vfx"] {
        let dir = assets_dir.join(sub);
        if dir.is_dir() {
            collect_yaml_files(assets_dir, &dir, &mut files);
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut passed = 0usize;
    let mut errors = Vec::new();
    let mut rows = Vec::new();
    for (rel, path) in files {
        let Ok(text) = fs::read_to_string(&path) else {
            errors.push(format!("{rel}: unreadable file"));
            continue;
        };
        let mut row = Value::empty_map();
        row.insert("path", Value::Str(rel.clone()));
        match validate_and_cascade_yaml(assets_dir, &rel, &text) {
            Ok((domain, id, cascaded)) => {
                passed += 1;
                row.insert("ok", Value::Bool(true));
                row.insert("domain", Value::Str(domain.as_str().into()));
                row.insert("id", Value::Str(id));
                row.insert("cascaded_count", Value::Int(cascaded.len() as i64));
            }
            Err(e) => {
                let line_tag = locate_error_line(&text, &e).map(|l| format!(" (line {l})")).unwrap_or_default();
                errors.push(format!("{rel}{line_tag}: {e}"));
                row.insert("ok", Value::Bool(false));
                row.insert("error", Value::Str(e));
            }
        }
        rows.push(row);
    }
    let mut data = Value::empty_map();
    data.insert("passed", Value::Int(passed as i64));
    data.insert("failed", Value::Int(errors.len() as i64));
    data.insert("graphs", Value::Seq(rows));
    (passed, errors, data)
}

/// Lightweight poll-based incremental YAML file watcher with ring-buffered hot-reload events.
#[derive(Debug, Default)]
pub struct AssetHotReloadWatcher {
    stamps: BTreeMap<String, FileStamp>,
    events: VecDeque<HotReloadEvent>,
    next_seq: u64,
    initialized: bool,
}

impl AssetHotReloadWatcher {
    pub fn new() -> Self {
        Self { next_seq: 1, ..Self::default() }
    }

    pub fn poll_changes(&mut self, assets_dir: &Path) -> Vec<HotReloadEvent> {
        let mut files = Vec::new();
        collect_yaml_files(assets_dir, assets_dir, &mut files);
        let mut fresh = Vec::new();

        let now_ns = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (rel, path) in files {
            let Ok(meta) = fs::metadata(&path) else { continue };
            let mtime_ns = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            let len = meta.len();
            let prev = self.stamps.get(&rel).copied();
            if let Some(p) = prev {
                let stale_safe = now_ns.saturating_sub(mtime_ns) > 2_000_000_000;
                if stale_safe && p.len == len && p.mtime_ns == mtime_ns {
                    continue;
                }
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let hash64 = fnv1a_64(&bytes);
            let stamp = FileStamp { len, mtime_ns, hash64 };
            if prev.is_some_and(|p| p.hash64 == hash64) {
                self.stamps.insert(rel, stamp);
                continue;
            }
            self.stamps.insert(rel.clone(), stamp);
            if !self.initialized {
                continue;
            }

            let t0 = Instant::now();
            let yaml = String::from_utf8_lossy(&bytes).into_owned();
            let seq = self.next_seq;
            self.next_seq += 1;
            let ev = match validate_and_cascade_yaml(assets_dir, &rel, &yaml) {
                Ok((domain, id, cascaded_ids)) => HotReloadEvent {
                    seq, ok: true, domain, id, rel_path: rel, cascaded_ids, yaml: Some(yaml),
                    error_line: None, error_message: None, elapsed_ms: t0.elapsed().as_millis() as u64,
                },
                Err(e) => HotReloadEvent {
                    seq, ok: false, domain: classify_asset_yaml_path(&rel),
                    id: Path::new(&rel).file_stem().and_then(|s| s.to_str()).unwrap_or("unknown").into(),
                    rel_path: rel, cascaded_ids: vec![], yaml: None,
                    error_line: locate_error_line(&yaml, &e), error_message: Some(e),
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                },
            };
            if self.events.len() >= MAX_EVENT_RING {
                self.events.pop_front();
            }
            self.events.push_back(ev.clone());
            fresh.push(ev);
        }
        self.initialized = true;
        fresh
    }

    pub fn events_since(&self, since_seq: u64) -> Vec<HotReloadEvent> {
        self.events.iter().filter(|e| e.seq > since_seq).cloned().collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_watcher_detects_yaml_edit_and_extracts_error_line() {
        let dir = std::env::temp_dir().join(format!("xf_hr_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("ui")).unwrap();
        let ws_tok = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/ui/tokens.yaml");
        let base_tok = fs::read_to_string(&ws_tok).unwrap();
        let tok = dir.join("ui/tokens.yaml");
        fs::write(&tok, &base_tok).unwrap();

        let mut watcher = AssetHotReloadWatcher::new();
        assert!(watcher.poll_changes(&dir).is_empty(), "baseline scan emits 0 events");

        let edited = base_tok.replace("#CFA04A", "#D8AD58");
        assert_ne!(edited, base_tok, "tokens.yaml should contain #CFA04A");
        fs::write(&tok, &edited).unwrap();
        let evs = watcher.poll_changes(&dir);
        assert_eq!(evs.len(), 1);
        assert!(evs[0].ok, "valid token edit should pass: {:?}", evs[0].error_message);
        assert_eq!(evs[0].domain, HotReloadDomain::UiTokens);
        assert!(evs[0].elapsed_ms < 200);

        fs::write(&tok, "id: ui_tokens\ncolors:\n  bad: [unclosed\n").unwrap();
        let errs = watcher.poll_changes(&dir);
        assert_eq!(errs.len(), 1);
        assert!(!errs[0].ok);
        assert!(errs[0].error_line.is_some(), "should extract line from {:?}", errs[0].error_message);
        assert_eq!(watcher.events_since(1).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn strict_declarative_graph_validation_accepts_workspace_assets() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let (passed, errors, _data) = validate_all_declarative_graphs(&assets);
        assert!(passed >= 30, "expected >= 30 declarative YAML graphs, got {}", passed);
        assert!(errors.is_empty(), "strict graph validation errors: {:?}", errors);
    }
}
