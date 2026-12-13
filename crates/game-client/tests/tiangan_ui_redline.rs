//! CI redline gate guaranteeing Tiangan 5-tier Grade (`甲/乙/丙/丁/戊`) across
//! `game-client/src`, `web-client/ui` (source JS), `xianmeng-cli/src`, `agent-fleet/src`, and `xianarena/src`.

use std::path::Path;

fn scan_dir_for_forbidden(dir: &Path, exts: &[&str], forbidden: &[&str], scanned: &mut usize) {
    if !dir.exists() {
        return;
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "dist" || name == "node_modules" {
                continue;
            }
            scan_dir_for_forbidden(&path, exts, forbidden, scanned);
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !exts.contains(&ext) {
            continue;
        }
        *scanned += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        for (idx, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.starts_with("/*") {
                continue;
            }
            for pat in forbidden {
                assert!(
                    !line.contains(pat),
                    "{}:{} still contains user-facing legacy grade string '{pat}': {trimmed}",
                    path.display(),
                    idx + 1
                );
            }
        }
    }
}

#[test]
fn client_web_cli_fleet_and_arena_have_zero_user_facing_sabcd_grade_leaks() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().unwrap().parent().unwrap();
    let forbidden = [
        "S级", "A级", "B级", "C级", "D级",
        "S 级", "A 级", "B 级", "C 级", "D 级",
        "S品", "A品", "B品", "C品", "D品",
        "A+ ", "A+市", "A+可", "C→S",
        "{:?}品", "{:?} 级", "{:?}级",
    ];
    let mut scanned = 0usize;
    scan_dir_for_forbidden(&root.join("crates/game-client/src"), &["rs"], &forbidden, &mut scanned);
    scan_dir_for_forbidden(&root.join("web-client/ui"), &["js"], &forbidden, &mut scanned);
    let html_path = root.join("web-client/index.html");
    let html_text = std::fs::read_to_string(&html_path).unwrap();
    for (idx, line) in html_text.lines().enumerate() {
        for pat in &forbidden {
            assert!(
                !line.contains(pat),
                "{}:{} still contains legacy grade string '{pat}': {}",
                html_path.display(),
                idx + 1,
                line.trim()
            );
        }
    }
    scanned += 1;
    scan_dir_for_forbidden(&root.join("crates/xianmeng-cli/src"), &["rs"], &forbidden, &mut scanned);
    scan_dir_for_forbidden(&root.join("crates/agent-fleet/src"), &["rs"], &forbidden, &mut scanned);
    scan_dir_for_forbidden(&root.join("crates/xianarena/src"), &["rs"], &forbidden, &mut scanned);
    assert!(scanned >= 80, "expected >= 80 client/web/CLI/fleet/arena files scanned, got {scanned}");
}
