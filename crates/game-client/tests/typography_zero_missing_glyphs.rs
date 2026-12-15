//! Verification gate for TODO #15:
//! 1. All 4 Guofeng font subsets exist (`xianmeng_body/cjk.otf`, `xianmeng_display.otf`,
//!    `xianmeng_kai.ttf`, `xianmeng_num.ttf`), pass gzip budget (`<= 320 KiB` extra),
//!    and report 100.0% coverage (`0` missing glyphs).
//! 2. Installing all 4 fonts in `EguiHostState` renders 6-level semantic typography,
//!    gold-foil calligraphy titles, and all notorious previously-missing 28-Mansions/HUD strings
//!    with ZERO `?` fallback tofu glyphs in egui's font atlas.
//! 3. Zero forbidden bare Unicode emojis remain in `crates/game-client/src/ui/`.

use std::fs;
use std::path::PathBuf;

use game_client::ui::egui_host::EguiHostState;
use game_client::ui::typography::{
    find_forbidden_ui_emoji, paint_gold_foil_title, paint_outlined_plaque_text, rich_body,
    rich_caption, rich_display, rich_heading, rich_numeric, rich_title, font_display,
    ui_gold_plaque_heading, ui_tabular_stat,
};
use game_client::ui::ui_theme::{GOLD_HI, JADE_HI};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn multi_font_subsets_exist_install_cleanly_and_render_zero_missing_glyphs() {
    let fonts_dir = repo_root().join("web-client/fonts");
    let body = fs::read(fonts_dir.join("xianmeng_cjk.otf")).expect("read xianmeng_cjk.otf");
    let body_copy = fs::read(fonts_dir.join("xianmeng_body.otf")).expect("read xianmeng_body.otf");
    let display = fs::read(fonts_dir.join("xianmeng_display.otf")).expect("read xianmeng_display.otf");
    let kai = fs::read(fonts_dir.join("xianmeng_kai.ttf")).expect("read xianmeng_kai.ttf");
    let num = fs::read(fonts_dir.join("xianmeng_num.ttf")).expect("read xianmeng_num.ttf");
    assert_eq!(body.len(), body_copy.len(), "xianmeng_cjk.otf and xianmeng_body.otf must stay synced");

    // Verify JSON coverage report shows 100.0% coverage & gzip delta <= 320 KiB
    let report_raw = fs::read_to_string(fonts_dir.join("font_coverage_report.json"))
        .expect("read font_coverage_report.json");
    let report: serde_json::Value = serde_json::from_str(&report_raw).expect("parse report json");
    assert_eq!(report["missing_count"].as_u64(), Some(0), "font coverage report has missing glyphs");
    assert_eq!(report["ui_emoji_violations"].as_u64(), Some(0), "UI emoji violations must be 0");
    let extra_gz = report["extra_multi_font_gzip_bytes"].as_u64().unwrap_or(u64::MAX);
    assert!(extra_gz <= 320 * 1024, "multi-font gzip delta {extra_gz} exceeds 320 KiB budget");

    let mut host = EguiHostState::new();
    host.install_cjk_font(body).expect("install body font");
    host.install_display_font(display).expect("install display font");
    host.install_calligraphy_font(kai).expect("install calligraphy font");
    host.install_numeric_font(num).expect("install numeric font");
    assert_eq!(host.installed_font_roles(), [true, true, true, true]);

    // Previously problematic strings from screenshots + 28-Mansions + HUD + tabular numbers
    let probe_strings = [
        "仙盟斩道 · 御剑凌云 · 灵兽相伴",
        "斗木獬 · 女土蝠 · 昴日鸡 · 氐土貉 · 井木犴 · 柳土獐",
        "御灵驿站 · 行囊 · 必+1掷骰 · 「燃」全燃 · 【锁定】多关副本",
        "乾坤震巽坎离艮兑 · 紫霄神雷 · 青莲济世 · 12,345 / 99s",
    ];

    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0))),
        ..Default::default()
    };
    let mut out = host.ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui_gold_plaque_heading(ui, "仙 盟 斩 道", 24.0);
            ui.label(rich_display("问道选星 · 二十八宿"));
            ui.label(rich_title("长安城 · 万灵栖境"));
            ui.label(rich_heading("斗木獬 · 女土蝠 · 御灵驿站"));
            for s in &probe_strings {
                ui.label(rich_body(*s));
            }
            ui.label(rich_caption("注：全仓 2057 字 100.0% 零缺字闭环"));
            ui.label(rich_numeric("HP 12,480 / 12,480  ·  99s  ·  ×1.85", GOLD_HI));
            ui_tabular_stat(ui, "银两", "98,420", GOLD_HI);
            ui_tabular_stat(ui, "定灵玉", "320", JADE_HI);

            let (rect, _) = ui.allocate_exact_size(egui::vec2(260.0, 48.0), egui::Sense::hover());
            paint_gold_foil_title(ui.painter(), rect.center(), egui::Align2::CENTER_CENTER, "天剑阁", 22.0, true);
            paint_outlined_plaque_text(
                ui.painter(),
                rect.center_bottom(),
                egui::Align2::CENTER_BOTTOM,
                "破防暴击",
                font_display(16.0),
                GOLD_HI,
                egui::Color32::BLACK,
                1.2,
            );
        });
    });
    let shapes_len = out.shapes.len();
    out.textures_delta.clear();
    assert!(shapes_len > 15, "typography demo must emit rich shaped text primitives");

    // Verify egui font atlas resolved every character in probe_strings to a non-replacement glyph
    host.ctx.fonts_mut(|fonts| {
        for s in &probe_strings {
            let galley = fonts.layout_no_wrap((*s).to_string(), egui::FontId::proportional(14.0), GOLD_HI);
            let q_galley = fonts.layout_no_wrap("?".to_string(), egui::FontId::proportional(14.0), GOLD_HI);
            let q_uv = q_galley.rows.first().and_then(|r| r.glyphs.first()).map(|g| g.uv_rect);
            for row in &galley.rows {
                for g in &row.glyphs {
                    if g.chr != '?' && g.chr != ' ' {
                        assert!(
                            Some(g.uv_rect) != q_uv || g.uv_rect.size.x <= 0.0,
                            "Glyph '{}' (U+{:04X}) fell back to '?' replacement tofu!",
                            g.chr,
                            g.chr as u32
                        );
                    }
                }
            }
        }
    });
}

#[test]
fn ui_directory_contains_zero_forbidden_bare_emojis() {
    let ui_dir = repo_root().join("crates/game-client/src/ui");
    let mut stack = vec![ui_dir];
    let mut violations = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read ui dir").flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                let txt = fs::read_to_string(&p).expect("read ui rs");
                for (ln, line) in txt.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    if let Some(ch) = find_forbidden_ui_emoji(code) {
                        violations.push(format!("{}:{}: '{}' (U+{:04X})", p.display(), ln + 1, ch, ch as u32));
                    }
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Forbidden bare Unicode emojis found in UI source:\n{}",
        violations.join("\n")
    );
}
