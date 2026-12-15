//! Platform-neutral (Native + WASM) `egui 0.36` UI Host:
//! - Manages `egui::Context`, Guofeng Dark-Ink/Gold theme, and on-demand CJK font installation
//! - Buffers pointer, wheel, keyboard, and Chinese IME composition events (`Preedit` / `Commit`)
//! - Lazily uploads procedural `xianforge` icons into `egui::TextureHandle` cache
//! - Reports `wants_pointer`, `wants_keyboard`, and active IME cursor rect for zero click-through.

use std::collections::HashMap;
use std::sync::Arc;

use game_data::Grade;

use crate::atlas::render_procedural_icon;
use crate::catalog::AssetCatalog;
use crate::ui::ui_motion::UiMotionStore;
use crate::ui::ui_theme::{apply_guofeng_theme, BORDER_GOLD, GOLD_HI, SAFE_HI, TEXT_SECONDARY};

const CJK_FONT_KEY: &str = "xianmeng_cjk";
const DISPLAY_FONT_KEY: &str = "xianmeng_display";
const CALLIGRAPHY_FONT_KEY: &str = "xianmeng_kai";
const NUMERIC_FONT_KEY: &str = "xianmeng_num";

pub const FONT_FAMILY_DISPLAY: &str = "display";
pub const FONT_FAMILY_CALLIGRAPHY: &str = "calligraphy";
pub const FONT_FAMILY_NUMERIC: &str = "numeric";

/// Platform-neutral state driving pure-Rust `egui` UI over the `wgpu` 2.5D scene.
pub struct EguiHostState {
    pub ctx: egui::Context,
    pending_events: Vec<egui::Event>,
    pointer_pos: Option<egui::Pos2>,
    modifiers: egui::Modifiers,
    pixels_per_point: f32,
    cjk_font_loaded: bool,
    cjk_font_bytes: usize,
    font_body: Option<Arc<egui::FontData>>,
    font_display: Option<Arc<egui::FontData>>,
    font_calligraphy: Option<Arc<egui::FontData>>,
    font_numeric: Option<Arc<egui::FontData>>,
    wants_pointer: bool,
    wants_keyboard: bool,
    ime_cursor_rect: Option<[f32; 4]>,
    pub diag_visible: bool,
    pub diag_ime_text: String,
    icon_textures: HashMap<String, egui::TextureHandle>,
    pub motion: UiMotionStore,
}

impl Default for EguiHostState {
    fn default() -> Self {
        Self::new()
    }
}

impl EguiHostState {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        apply_guofeng_theme(&ctx);
        Self {
            ctx,
            pending_events: Vec::with_capacity(32),
            pointer_pos: None,
            modifiers: egui::Modifiers::NONE,
            pixels_per_point: 1.0,
            cjk_font_loaded: false,
            cjk_font_bytes: 0,
            font_body: None,
            font_display: None,
            font_calligraphy: None,
            font_numeric: None,
            wants_pointer: false,
            wants_keyboard: false,
            ime_cursor_rect: None,
            diag_visible: false,
            diag_ime_text: "仙盟问道 · 纯Rust WASM中文输入测试".to_string(),
            icon_textures: HashMap::new(),
            motion: UiMotionStore::new(),
        }
    }

    fn validate_font_bytes(bytes: &[u8]) -> Result<(), String> {
        if bytes.len() < 64 {
            return Err("Font buffer too small".into());
        }
        let magic = &bytes[..4];
        let valid_magic = magic == b"OTTO"
            || magic == [0x00, 0x01, 0x00, 0x00]
            || magic == b"true"
            || magic == b"ttcf";
        if !valid_magic {
            return Err("Unsupported font header (expected OTF/TTF)".into());
        }
        Ok(())
    }

    fn rebuild_font_definitions(&self) {
        let mut fonts = egui::FontDefinitions::default();
        if let Some(ref body) = self.font_body {
            fonts.font_data.insert(CJK_FONT_KEY.to_owned(), Arc::clone(body));
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, CJK_FONT_KEY.to_owned());
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, CJK_FONT_KEY.to_owned());
        }
        if let Some(ref disp) = self.font_display {
            fonts.font_data.insert(DISPLAY_FONT_KEY.to_owned(), Arc::clone(disp));
        }
        if let Some(ref kai) = self.font_calligraphy {
            fonts.font_data.insert(CALLIGRAPHY_FONT_KEY.to_owned(), Arc::clone(kai));
        }
        if let Some(ref num) = self.font_numeric {
            fonts.font_data.insert(NUMERIC_FONT_KEY.to_owned(), Arc::clone(num));
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, NUMERIC_FONT_KEY.to_owned());
        }

        // Named Guofeng semantic families always cascade cleanly to body font (0 missing glyphs)
        let mut disp_chain = Vec::new();
        if self.font_display.is_some() { disp_chain.push(DISPLAY_FONT_KEY.to_owned()); }
        if self.font_body.is_some() { disp_chain.push(CJK_FONT_KEY.to_owned()); }
        fonts.families.insert(egui::FontFamily::Name(Arc::from(FONT_FAMILY_DISPLAY)), disp_chain);

        let mut kai_chain = Vec::new();
        if self.font_calligraphy.is_some() { kai_chain.push(CALLIGRAPHY_FONT_KEY.to_owned()); }
        if self.font_display.is_some() { kai_chain.push(DISPLAY_FONT_KEY.to_owned()); }
        if self.font_body.is_some() { kai_chain.push(CJK_FONT_KEY.to_owned()); }
        fonts.families.insert(egui::FontFamily::Name(Arc::from(FONT_FAMILY_CALLIGRAPHY)), kai_chain);

        let mut num_chain = Vec::new();
        if self.font_numeric.is_some() { num_chain.push(NUMERIC_FONT_KEY.to_owned()); }
        if self.font_body.is_some() { num_chain.push(CJK_FONT_KEY.to_owned()); }
        fonts.families.insert(egui::FontFamily::Name(Arc::from(FONT_FAMILY_NUMERIC)), num_chain);

        self.ctx.set_fonts(fonts);
        self.ctx.data_mut(|d| d.insert_temp(egui::Id::new("xm_guofeng_fonts_bound"), true));
    }

    /// Install the primary Noto Sans CJK SC body font (`.otf`/`.ttf`).
    pub fn install_cjk_font(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        Self::validate_font_bytes(&bytes)?;
        let byte_len = bytes.len();
        self.font_body = Some(Arc::new(egui::FontData::from_owned(bytes)));
        self.cjk_font_loaded = true;
        self.cjk_font_bytes = byte_len;
        self.rebuild_font_definitions();
        Ok(byte_len)
    }

    /// Install the Noto Serif CJK Bold display/title subset font (`FontFamily::Name("display")`).
    pub fn install_display_font(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        Self::validate_font_bytes(&bytes)?;
        let n = bytes.len();
        self.font_display = Some(Arc::new(egui::FontData::from_owned(bytes)));
        self.rebuild_font_definitions();
        Ok(n)
    }

    /// Install the AR PL UKai CN calligraphy subset font (`FontFamily::Name("calligraphy")`).
    pub fn install_calligraphy_font(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        Self::validate_font_bytes(&bytes)?;
        let n = bytes.len();
        self.font_calligraphy = Some(Arc::new(egui::FontData::from_owned(bytes)));
        self.rebuild_font_definitions();
        Ok(n)
    }

    /// Install the Noto Sans Mono Bold tabular numeric subset font (`FontFamily::Name("numeric")`).
    pub fn install_numeric_font(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        Self::validate_font_bytes(&bytes)?;
        let n = bytes.len();
        self.font_numeric = Some(Arc::new(egui::FontData::from_owned(bytes)));
        self.rebuild_font_definitions();
        Ok(n)
    }

    pub fn installed_font_roles(&self) -> [bool; 4] {
        [
            self.font_body.is_some(),
            self.font_display.is_some(),
            self.font_calligraphy.is_some(),
            self.font_numeric.is_some(),
        ]
    }

    pub fn cjk_font_loaded(&self) -> bool {
        self.cjk_font_loaded
    }

    pub fn cjk_font_bytes(&self) -> usize {
        self.cjk_font_bytes
    }

    pub fn wants_pointer(&self) -> bool {
        self.wants_pointer
    }

    pub fn wants_keyboard(&self) -> bool {
        self.wants_keyboard
    }

    pub fn ime_cursor_rect(&self) -> Option<[f32; 4]> {
        self.ime_cursor_rect
    }

    /// Advance the UI micro-interaction & shader animation clock once per frame (`dt_sec`).
    pub fn step_frame_clock(&mut self, dt_sec: f32) {
        self.motion.advance_clock(dt_sec);
    }

    pub fn ui_time_sec(&self) -> f32 {
        self.motion.time_sec
    }

    pub fn icon_cache_len(&self) -> usize {
        self.icon_textures.len()
    }

    pub fn set_pixels_per_point(&mut self, ppp: f32) {
        self.pixels_per_point = ppp.clamp(0.5, 4.0);
    }

    pub fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }

    /// Lazily rasterize a procedural `xianforge` icon and cache it as an `egui::TextureId`.
    pub fn ensure_procedural_icon(
        &mut self,
        catalog: &AssetCatalog,
        asset_id: &str,
        grade: Grade,
        size: u32,
    ) -> Option<egui::TextureId> {
        let clamped = size.clamp(24, 160);
        let key = format!("{asset_id}:{grade:?}:{clamped}");
        if let Some(handle) = self.icon_textures.get(&key) {
            return Some(handle.id());
        }
        let is_actor = asset_id.starts_with("pet_")
            || asset_id.starts_with("mob_")
            || asset_id.starts_with("boss_")
            || asset_id.starts_with("hero_")
            || asset_id.starts_with("npc_");
        let img = if is_actor && clamped >= 48 {
            let theme = if asset_id.starts_with("pet_") || asset_id.starts_with("mob_") {
                crate::rendering::portrait_studio::PortraitTheme::SpiritPet(grade)
            } else {
                crate::rendering::portrait_studio::PortraitTheme::CelestialNpc
            };
            crate::rendering::portrait_studio::render_asset_portrait_studio_rgba(
                catalog,
                asset_id,
                theme,
                Some(grade),
                clamped.max(96),
            )
            .ok()?
        } else {
            let model = catalog.compile_visual_with_grade(asset_id, grade).ok()?;
            render_procedural_icon(&model, grade, false, clamped)
        };
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            &img.data,
        );
        let handle = self
            .ctx
            .load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.icon_textures.insert(key, handle);
        Some(tid)
    }

    pub fn push_pointer_move(&mut self, css_x: f32, css_y: f32) {
        let pos = egui::pos2(css_x, css_y);
        self.pointer_pos = Some(pos);
        self.pending_events.push(egui::Event::PointerMoved(pos));
    }

    pub fn push_pointer_button(&mut self, css_x: f32, css_y: f32, button: u8, pressed: bool) {
        let pos = egui::pos2(css_x, css_y);
        self.pointer_pos = Some(pos);
        let btn = match button {
            1 => egui::PointerButton::Middle,
            2 => egui::PointerButton::Secondary,
            _ => egui::PointerButton::Primary,
        };
        self.pending_events.push(egui::Event::PointerMoved(pos));
        self.pending_events.push(egui::Event::PointerButton {
            pos,
            button: btn,
            pressed,
            modifiers: self.modifiers,
        });
    }

    pub fn push_pointer_gone(&mut self) {
        self.pointer_pos = None;
        self.pending_events.push(egui::Event::PointerGone);
    }

    pub fn push_scroll(&mut self, delta_x: f32, delta_y: f32) {
        self.pending_events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-delta_x, -delta_y),
            phase: egui::TouchPhase::Move,
            modifiers: self.modifiers,
        });
    }

    pub fn push_key(
        &mut self,
        dom_key: &str,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    ) {
        self.modifiers = egui::Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: meta,
            command: ctrl || meta,
        };
        self.pending_events
            .push(egui::Event::ModifiersChanged(self.modifiers));
        if let Some(key) = map_dom_key(dom_key) {
            self.pending_events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: self.modifiers,
            });
        }
    }

    pub fn push_text(&mut self, text: &str) {
        if !text.is_empty() {
            self.pending_events.push(egui::Event::Text(text.to_owned()));
        }
    }

    pub fn push_ime_preedit(&mut self, text: &str) {
        self.pending_events
            .push(egui::Event::Ime(egui::ImeEvent::Preedit {
                text: text.to_owned(),
                active_range_chars: None,
            }));
    }

    pub fn push_ime_commit(&mut self, text: &str) {
        self.pending_events
            .push(egui::Event::Ime(egui::ImeEvent::Commit(text.to_owned())));
    }

    /// Execute one immediate-mode `egui` frame and record hit-testing & IME output flags.
    pub fn run_frame<F>(
        &mut self,
        phys_w: u32,
        phys_h: u32,
        time_sec: f64,
        mut build_ui: F,
    ) -> egui::FullOutput
    where
        F: FnMut(&mut egui::Ui, &mut bool, &mut String),
    {
        let ppp = self.pixels_per_point.max(0.5);
        let logical_w = (phys_w.max(1) as f32) / ppp;
        let logical_h = (phys_h.max(1) as f32) / ppp;
        let mut raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(logical_w, logical_h),
            )),
            time: Some(time_sec),
            events: std::mem::take(&mut self.pending_events),
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);

        let mut diag_visible = self.diag_visible;
        let mut diag_ime_text = std::mem::take(&mut self.diag_ime_text);
        let output = self.ctx.run_ui(raw_input, |ui| {
            build_ui(ui, &mut diag_visible, &mut diag_ime_text);
        });
        self.diag_visible = diag_visible;
        self.diag_ime_text = diag_ime_text;

        self.wants_pointer =
            self.ctx.is_pointer_over_egui() || self.ctx.egui_wants_pointer_input();
        self.wants_keyboard = self.ctx.egui_wants_keyboard_input();
        self.ime_cursor_rect = output.platform_output.ime.map(|ime| {
            [
                ime.cursor_rect.min.x,
                ime.cursor_rect.min.y,
                ime.cursor_rect.width(),
                ime.cursor_rect.height(),
            ]
        });
        output
    }

    /// Render the toggleable (`Alt+R`) Pure-Rust WASM `egui-wgpu` CJK & IME Verification Window.
    pub fn render_probe_window(
        ui: &mut egui::Ui,
        open: &mut bool,
        ime_text: &mut String,
        cjk_loaded: bool,
        cjk_bytes: usize,
        backend_name: &str,
        scene_tris: usize,
    ) {
        if !*open {
            return;
        }
        egui::Window::new("仙盟问道 · 纯 Rust WASM UI 底座自检 (Alt+R)")
            .open(open)
            .resizable(false)
            .default_width(360.0)
            .frame(egui::Frame::window(ui.style()).stroke(egui::Stroke::new(1.2, BORDER_GOLD)))
            .show(ui.ctx(), |ui| {
                ui.colored_label(
                    GOLD_HI,
                    "egui 0.36 + egui-wgpu 0.36 直接运行于浏览器 WASM Canvas",
                );
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("图形后端：");
                    ui.colored_label(SAFE_HI, backend_name);
                    ui.separator();
                    ui.label(format!("场景三角面：{scene_tris}"));
                });
                ui.horizontal(|ui| {
                    ui.label("中文字体：");
                    if cjk_loaded {
                        ui.colored_label(
                            SAFE_HI,
                            format!("Noto Sans CJK SC 子集已加载 ({:.1} KiB)", cjk_bytes as f64 / 1024.0),
                        );
                    } else {
                        ui.colored_label(TEXT_SECONDARY, "正在后台加载中文字体…");
                    }
                });
                ui.add_space(6.0);
                ui.label("中文输入法（IME）联调框：");
                ui.add(
                    egui::TextEdit::singleline(ime_text)
                        .desired_width(f32::INFINITY)
                        .hint_text("在此直接输入中文测试拼音输入法…"),
                );
                ui.colored_label(
                    TEXT_SECONDARY,
                    "提示：窗口内点击/拖拽/滚轮均由 Rust egui 截获，不会穿透到底层 2.5D 地图。",
                );
            });
    }
}

/// Map standard browser `KeyboardEvent.key` strings onto `egui::Key`.
pub fn map_dom_key(key: &str) -> Option<egui::Key> {
    use egui::Key;
    Some(match key {
        "Backspace" => Key::Backspace, "Enter" => Key::Enter, "Tab" => Key::Tab,
        "Escape" => Key::Escape, "Delete" => Key::Delete, "Home" => Key::Home,
        "End" => Key::End, "PageUp" => Key::PageUp, "PageDown" => Key::PageDown,
        "ArrowDown" => Key::ArrowDown, "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight, "ArrowUp" => Key::ArrowUp, " " => Key::Space,
        "a" | "A" => Key::A, "b" | "B" => Key::B, "c" | "C" => Key::C, "d" | "D" => Key::D,
        "e" | "E" => Key::E, "f" | "F" => Key::F, "g" | "G" => Key::G, "h" | "H" => Key::H,
        "i" | "I" => Key::I, "j" | "J" => Key::J, "k" | "K" => Key::K, "l" | "L" => Key::L,
        "m" | "M" => Key::M, "n" | "N" => Key::N, "o" | "O" => Key::O, "p" | "P" => Key::P,
        "q" | "Q" => Key::Q, "r" | "R" => Key::R, "s" | "S" => Key::S, "t" | "T" => Key::T,
        "u" | "U" => Key::U, "v" | "V" => Key::V, "w" | "W" => Key::W, "x" | "X" => Key::X,
        "y" | "Y" => Key::Y, "z" | "Z" => Key::Z,
        "0" => Key::Num0, "1" => Key::Num1, "2" => Key::Num2, "3" => Key::Num3, "4" => Key::Num4,
        "5" => Key::Num5, "6" => Key::Num6, "7" => Key::Num7, "8" => Key::Num8, "9" => Key::Num9,
        _ => return None,
    })
}
