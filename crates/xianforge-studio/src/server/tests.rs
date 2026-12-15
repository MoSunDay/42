//! Unit tests for server HTTP helpers, HTML partial expansion, and nested static asset serving.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use super::http::{expand_html_includes, parse_byte_range, serve_safe_subpath, HttpRequest};
use super::router::route_request;
use super::ConsoleState;

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("xianforge_srv_{label}_{}_{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_expand_html_includes_resolves_safe_partials_and_preserves_invalid() {
    let web_dir = unique_temp_dir("includes");
    fs::create_dir_all(web_dir.join("partials")).unwrap();
    fs::write(web_dir.join("partials/header.html"), "<header>XianForge</header>").unwrap();
    fs::write(web_dir.join("partials/footer.html"), "<footer>Done</footer>").unwrap();
    fs::write(web_dir.join("partials/script.js"), "console.log('blocked');").unwrap();

    let input = concat!(
        "<!doctype html><html><body>\n",
        "<!-- @include partials/header.html -->\n",
        "<!-- normal comment -->\n",
        "<!-- @include ../escape.html -->\n",
        "<!-- @include /etc/passwd.html -->\n",
        "<!-- @include partials/script.js -->\n",
        "<!-- @include partials/missing.html -->\n",
        "<!--   @include   partials/footer.html   -->\n",
        "</body></html>",
    );

    let expanded = expand_html_includes(&web_dir, input);
    assert!(expanded.contains("<header>XianForge</header>"));
    assert!(expanded.contains("<footer>Done</footer>"));
    assert!(expanded.contains("<!-- normal comment -->"));
    assert!(expanded.contains("<!-- @include ../escape.html -->"));
    assert!(expanded.contains("<!-- @include /etc/passwd.html -->"));
    assert!(expanded.contains("<!-- @include partials/script.js -->"));
    assert!(expanded.contains("<!-- @include partials/missing.html -->"));
    assert!(!expanded.contains("console.log('blocked')"));

    let _ = fs::remove_dir_all(&web_dir);
}

#[test]
fn test_route_index_expands_includes_before_boot_injection_and_serves_nested_web() {
    let root = unique_temp_dir("route_ssr");
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::create_dir_all(root.join("web/partials")).unwrap();
    fs::create_dir_all(root.join("web/console")).unwrap();
    fs::create_dir_all(root.join("web/webgl")).unwrap();
    fs::write(
        root.join("web/index.html"),
        "<!doctype html><html><head><title>T</title></head><body><!-- @include partials/body.html --></body></html>",
    )
    .unwrap();
    fs::write(root.join("web/partials/body.html"), "<main id=\"app\">SSR OK</main>").unwrap();
    fs::write(root.join("web/console/state.js"), "window.STATE={};").unwrap();
    fs::write(root.join("web/webgl/shaders.js"), "window.SHADERS={};").unwrap();

    let state = Arc::new(Mutex::new(ConsoleState::new(&root)));
    let make_get = |path: &str| HttpRequest {
        method: "GET".into(),
        path: path.into(),
        query: String::new(),
        range: None,
        body: Vec::new(),
    };

    let (st, mime, body) = route_request(&make_get("/"), &state);
    assert_eq!(st, 200);
    assert_eq!(mime, "text/html; charset=utf-8");
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains("<main id=\"app\">SSR OK</main>"));
    assert!(html.contains("window.__XIANFORGE_BOOT__="));

    let (st, mime, body) = route_request(&make_get("/web/console/state.js"), &state);
    assert_eq!(st, 200);
    assert_eq!(mime, "application/javascript; charset=utf-8");
    assert_eq!(String::from_utf8(body).unwrap(), "window.STATE={};");

    let (st, mime, _) = route_request(&make_get("/web/webgl/shaders.js"), &state);
    assert_eq!(st, 200);
    assert_eq!(mime, "application/javascript; charset=utf-8");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_serve_safe_subpath_nested_web_assets_and_mime_types() {
    let web_dir = unique_temp_dir("static");
    fs::create_dir_all(web_dir.join("console")).unwrap();
    fs::create_dir_all(web_dir.join("webgl")).unwrap();
    fs::create_dir_all(web_dir.join("partials")).unwrap();
    fs::write(web_dir.join("console/state.js"), "export const s = 1;").unwrap();
    fs::write(web_dir.join("webgl/shaders.js"), "export const vs = '';").unwrap();
    fs::write(web_dir.join("console/theme.css"), "body{}").unwrap();
    fs::write(web_dir.join("partials/panel.html"), "<div>panel</div>").unwrap();
    fs::write(web_dir.join("console/meta.json"), "{\"ok\":true}").unwrap();
    fs::write(web_dir.join("console/icon.svg"), "<svg></svg>").unwrap();

    let cases = [
        ("console/state.js", "application/javascript; charset=utf-8"),
        ("webgl/shaders.js", "application/javascript; charset=utf-8"),
        ("console/theme.css", "text/css; charset=utf-8"),
        ("partials/panel.html", "text/html; charset=utf-8"),
        ("console/meta.json", "application/json; charset=utf-8"),
        ("console/icon.svg", "image/svg+xml"),
    ];
    for (rel, expected_mime) in cases {
        let (status, mime, body) = serve_safe_subpath(&web_dir, rel);
        assert_eq!(status, 200, "Failed to serve {rel}");
        assert_eq!(mime, expected_mime, "Wrong MIME for {rel}");
        assert!(!body.is_empty(), "Empty body for {rel}");
    }

    let (bad_status, _, _) = serve_safe_subpath(&web_dir, "../secret.txt");
    assert_eq!(bad_status, 400);

    let _ = fs::remove_dir_all(&web_dir);
}

#[test]
fn test_parse_byte_range_edge_cases() {
    assert_eq!(parse_byte_range("bytes=0-0", 10), Some((0, 0)));
    assert_eq!(parse_byte_range("bytes=5-20", 10), Some((5, 9)));
    assert_eq!(parse_byte_range("bytes=-3", 10), Some((7, 9)));
    assert_eq!(parse_byte_range("bytes=5-2", 10), None);
    assert_eq!(parse_byte_range("bytes=0-1", 0), None);
}

#[test]
fn test_paperdoll_dressing_room_catalog_compose_and_png_render() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir.parent().unwrap().parent().unwrap();
    let state = Arc::new(Mutex::new(ConsoleState::new(workspace)));

    let make_req = |method: &str, path: &str, body: &str| HttpRequest {
        method: method.into(),
        path: path.into(),
        query: String::new(),
        range: None,
        body: body.as_bytes().to_vec(),
    };

    // 1. GET /api/paperdoll/catalog -> 4 heroes, 6 slots, 6 styles, 5 tiers, 36 appearances
    let (st, mime, body) = route_request(&make_req("GET", "/api/paperdoll/catalog", ""), &state);
    assert_eq!(st, 200);
    assert!(mime.contains("application/json"));
    let cat = crate::core::data::parse_json(&String::from_utf8(body).unwrap()).unwrap();
    assert_eq!(cat.get("heroes").unwrap().as_seq().unwrap().len(), 4);
    assert_eq!(cat.get("slots").unwrap().as_seq().unwrap().len(), 6);
    assert_eq!(cat.get("styles").unwrap().as_seq().unwrap().len(), 52);
    assert_eq!(cat.get("tiers").unwrap().as_seq().unwrap().len(), 5);
    assert_eq!(cat.get("appearances").unwrap().as_seq().unwrap().len(), 312);

    // 2. POST /api/paperdoll/compose (plain under-robe vs 6-slot cross-style Jia+Burn mix!)
    let (st_plain, _, b_plain) = route_request(
        &make_req("POST", "/api/paperdoll/compose", r#"{"hero_id":"hero_xuancaie","pieces":[]}"#),
        &state,
    );
    assert_eq!(st_plain, 200);
    let v_plain = crate::core::data::parse_json(&String::from_utf8(b_plain).unwrap()).unwrap();
    assert_eq!(v_plain.get_str("cache_key", ""), "hero_xuancaie");
    assert_eq!(v_plain.get_i64("equipped_count", -1), 0);

    let mix_json = r#"{
        "hero_id": "hero_xuancaie",
        "pieces": [
            {"slot": "armor", "appearance_id": "app_armor_bingxue_gown", "grade": "Jia", "burn_active": true},
            {"slot": "helmet", "appearance_id": "app_helmet_chiyan_headband", "grade": "Jia", "burn_active": false},
            {"slot": "weapon", "appearance_id": "app_weapon_xuanlei_staff", "grade": "Jia", "burn_active": true},
            {"slot": "belt", "appearance_id": "app_belt_bingxue_ribbon", "grade": "Yi", "burn_active": false},
            {"slot": "boots", "appearance_id": "app_boots_qingyun_cloud", "grade": "Yi", "burn_active": false},
            {"slot": "necklace", "appearance_id": "app_neck_qingyun_ribbon", "grade": "Jia", "burn_active": false}
        ]
    }"#;
    let (st_mix, _, b_mix) = route_request(&make_req("POST", "/api/paperdoll/compose", mix_json), &state);
    assert_eq!(st_mix, 200);
    let v_mix = crate::core::data::parse_json(&String::from_utf8(b_mix).unwrap()).unwrap();
    assert_eq!(v_mix.get_i64("equipped_count", 0), 6);
    assert!(v_mix.get_str("cache_key", "").contains("app_armor_bingxue_gown:Jia:B"));
    assert_eq!(v_mix.get("stats").unwrap().get_i64("bones", 0), 32);

    // 3. POST /api/paperdoll/render -> valid 2x SSAA PNG bytes!
    let (st_png, mime_png, png_bytes) =
        route_request(&make_req("POST", "/api/paperdoll/render", mix_json), &state);
    assert_eq!(st_png, 200);
    assert_eq!(mime_png, "image/png");
    assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
    assert!(png_bytes.len() > 4_000, "rendered PNG too small: {}", png_bytes.len());

    if let Ok(out_path) = std::env::var("XIANEQUIP_TODO16_PNG") {
        std::fs::write(out_path, &png_bytes).expect("save TODO #16 Studio PNG");
    }
}

#[test]
fn test_item_workshop_catalog_preview_scaffold_and_cui_commands() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir.parent().unwrap().parent().unwrap();
    let state = Arc::new(Mutex::new(ConsoleState::new(workspace)));

    let make_req = |method: &str, path: &str, body: &str| HttpRequest {
        method: method.into(),
        path: path.into(),
        query: String::new(),
        range: None,
        body: body.as_bytes().to_vec(),
    };

    // 1. GET /api/items/catalog -> 10 categories, 210 items, 81 blueprints, 0 warnings!
    let (st, mime, body) = route_request(&make_req("GET", "/api/items/catalog", ""), &state);
    assert_eq!(st, 200);
    assert!(mime.contains("application/json"));
    let cat = crate::core::data::parse_json(&String::from_utf8(body).unwrap()).unwrap();
    assert_eq!(cat.get("taxonomy").unwrap().as_seq().unwrap().len(), 10);
    assert_eq!(cat.get("grades").unwrap().as_seq().unwrap().len(), 5);
    assert_eq!(cat.get("items").unwrap().as_seq().unwrap().len(), 499);
    assert_eq!(cat.get("blueprints").unwrap().as_seq().unwrap().len(), 93);
    let summary = cat.get("summary").unwrap();
    assert!(summary.get_bool("ok", false), "item catalog check errors: {:?}", summary.get("errors"));
    assert_eq!(summary.get_i64("covered_items", 0), 499);
    assert_eq!(summary.get_i64("warning_count", -1), 0);

    // 2. GET /api/items/manifest & POST /api/items/check
    let (st_m, _, b_m) = route_request(&make_req("GET", "/api/items/manifest", ""), &state);
    assert_eq!(st_m, 200);
    let mval = crate::core::data::parse_json(&String::from_utf8(b_m).unwrap()).unwrap();
    assert_eq!(mval.get_str("schema", ""), "xianforge.item_workshop_manifest.v1");

    let (st_c, _, b_c) = route_request(&make_req("POST", "/api/items/check", ""), &state);
    assert_eq!(st_c, 200);
    let cval = crate::core::data::parse_json(&String::from_utf8(b_c).unwrap()).unwrap();
    assert!(cval.get_bool("ok", false));
    assert_eq!(cval.get_i64("covered_items", 0), 499);

    // 3. GET /api/assets includes item_category, item_sub_category, bound_item_count
    let (st_a, _, b_a) = route_request(&make_req("GET", "/api/assets", ""), &state);
    assert_eq!(st_a, 200);
    let aval = crate::core::data::parse_json(&String::from_utf8(b_a).unwrap()).unwrap();
    let chiyang = aval
        .get("assets")
        .unwrap()
        .as_seq()
        .unwrap()
        .iter()
        .find(|x| x.get_str("id", "") == "gem_chiyang")
        .expect("gem_chiyang asset");
    assert_eq!(chiyang.get_str("item_category", ""), "gem");
    assert_eq!(chiyang.get_str("item_sub_category", ""), "gem_patk");
    assert_eq!(chiyang.get_i64("bound_item_count", 0), 10);
    assert!(!chiyang.get_bool("unbound_warning", true));

    // 4. POST /api/items/preview-icon -> valid PNGs & distinct Tiangan 5-tier frames
    let (st_wu, mime_wu, png_wu) = route_request(
        &make_req("POST", "/api/items/preview-icon", r#"{"item_def_id":"gem_chiyang_lv07","grade":"Wu","size":96}"#),
        &state,
    );
    assert_eq!(st_wu, 200);
    assert_eq!(mime_wu, "image/png");
    assert!(png_wu.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
    let (st_jia, _, png_jia) = route_request(
        &make_req(
            "POST",
            "/api/items/preview-icon",
            r#"{"item_def_id":"gem_chiyang_lv07","grade":"Jia","burn_active":true,"bound":true,"size":96}"#,
        ),
        &state,
    );
    assert_eq!(st_jia, 200);
    assert!(png_jia.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
    assert_ne!(png_wu, png_jia, "Wu vs Jia+Burn frame overlay must differ visibly");

    // 5. POST /api/items/scaffold (dry_run) & isolated temp workspace write + CUI `item check|list|scaffold|sync`
    let (st_dry, _, b_dry) = route_request(
        &make_req(
            "POST",
            "/api/items/scaffold",
            r#"{"item_def_id":"mat_demo_celestial_iron","name":"天外陨铁","item_category":"material","item_sub_category":"regional_forge","dry_run":true}"#,
        ),
        &state,
    );
    assert_eq!(st_dry, 200);
    let dry_v = crate::core::data::parse_json(&String::from_utf8(b_dry).unwrap()).unwrap();
    assert!(dry_v.get_str("yaml", "").contains("bound_item_def_ids: [mat_demo_celestial_iron]"));
    assert!(dry_v.get("ir").is_some());

    let mut ctx = crate::cui::CuiContext::new(workspace.join("assets"), workspace.join("dist"));
    assert!(ctx.execute_line("item check").ok);
    assert!(ctx.execute_line("item sync").ok);
    let ls = ctx.execute_line("item list gem gem_patk");
    assert!(ls.ok && ls.output.contains("gem_chiyang_lv01") && ls.output.contains("gem_chiyang_lv10"));

    // Isolated temp workspace real scaffold write test (keeps repo pristine!)
    let tmp = unique_temp_dir("item_scaffold");
    let mut tmp_ctx = crate::cui::CuiContext::new(tmp.join("assets"), tmp.join("dist"));
    let sc = tmp_ctx.execute_line("item scaffold mat_star_crystal --name 星辰晶石 --cat material --sub regional_forge");
    assert!(sc.ok, "CUI item scaffold failed: {}", sc.output);
    let written = tmp.join("assets/items/mat_star_crystal.yaml");
    assert!(written.is_file());
    let content = fs::read_to_string(&written).unwrap();
    assert!(content.contains("item_category: material"));
    assert!(content.contains("bound_item_def_ids: [mat_star_crystal]"));
    let _ = fs::remove_dir_all(&tmp);
}
