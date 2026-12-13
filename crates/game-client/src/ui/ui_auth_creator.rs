//! Pure-Rust WASM/Native `egui 0.36` Two-Stage Auth State Machine & Dispatcher.
//!
//! Stage 1 (`AuthStage::Login`): Delegates to [`super::ui_login_modal::render_login_modal`].
//! Stage 2 (`AuthStage::CreateWanderer`): Delegates to [`super::ui_face_sculptor::render_creator_overlays`].
//! All UI frames, buttons, inputs, dividers, and emblem icons are rendered on-demand from pure-text
//! `assets/ui/*.yaml` blueprints through `xianforge-core` (zero static PNG bloat, zero `?` tofu).

use shared_proto::{
    default_appearance_for_gender, sanitize_hero_appearance, ClientMsg, GameErrorCode,
    HeroAppearance, HeroGender, ServerMsg,
};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_face_presets::{
    BROW_STYLES, EYE_COLORS, EYE_STYLES, FACE_SHAPES, HAIR_COLORS, HAIR_STYLES, MOUTH_STYLES,
    SKIN_TONES,
};
use crate::ui::ui_face_sculptor::render_creator_overlays;
use crate::ui::ui_login_modal::render_login_modal;
use crate::ui::ui_skin::UiSkinCache;

const PENDING_TIMEOUT_SECS: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthStage {
    #[default]
    Login,
    CreateWanderer,
    InGame,
}

#[derive(Debug, Clone)]
pub struct AuthCreatorUiState {
    pub stage: AuthStage,
    pub username: String,
    pub password: String,
    pub show_password: bool,
    pub char_name: String,
    pub appearance: HeroAppearance,
    pub closeup: bool,
    pub pending: Option<&'static str>,
    pub pending_since_sec: Option<f64>,
    pub last_frame_sec: f64,
    pub status_text: String,
    pub status_is_error: bool,
    pub skin: UiSkinCache,
    rng_state: u64,
}

impl Default for AuthCreatorUiState {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) const DEFAULT_LOGIN_STATUS: &str =
    "已有角色将直接进入游戏 · 新账号注册或登录后开启素衣捏脸创角";

const RAND_TITLES: &[&str] = &["青云", "紫霄", "流风", "玄玉", "太虚", "凌霜", "墨羽", "星河"];
const RAND_ROLES: &[&str] = &["剑尊", "道君", "仙子", "散人", "真人", "清客"];

impl AuthCreatorUiState {
    pub fn new() -> Self {
        Self {
            stage: AuthStage::Login,
            username: String::new(),
            password: String::new(),
            show_password: false,
            char_name: String::new(),
            appearance: default_appearance_for_gender(HeroGender::Male),
            closeup: false,
            pending: None,
            pending_since_sec: None,
            last_frame_sec: 0.0,
            status_text: DEFAULT_LOGIN_STATUS.to_string(),
            status_is_error: false,
            skin: UiSkinCache::new(),
            rng_state: 0x5EED_CAFE_1234_5678,
        }
    }

    pub fn stage_str(&self) -> &'static str {
        match self.stage {
            AuthStage::Login => "login",
            AuthStage::CreateWanderer => "create",
            AuthStage::InGame => "world",
        }
    }

    /// Track frame time and auto-recover `pending` state if WS drops or server response times out.
    pub fn on_frame_tick(&mut self, now_sec: f64, ws_connected: bool) {
        self.last_frame_sec = now_sec;
        if self.pending.is_some() {
            if !ws_connected {
                self.pending = None;
                self.pending_since_sec = None;
                self.status_is_error = true;
                self.status_text = "仙域网关连接中断，正在自动重连，请稍后重试".to_string();
            } else if let Some(since) = self.pending_since_sec {
                if now_sec - since > PENDING_TIMEOUT_SECS {
                    self.pending = None;
                    self.pending_since_sec = None;
                    self.status_is_error = true;
                    self.status_text = "网关响应超时，请点击重试注册或登录".to_string();
                }
            }
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng_state >> 16
    }

    pub fn generate_random_name(&mut self) -> String {
        let a = RAND_TITLES[(self.next_rand() as usize) % RAND_TITLES.len()];
        let b = RAND_ROLES[(self.next_rand() as usize) % RAND_ROLES.len()];
        let n = 10 + (self.next_rand() % 89);
        format!("{a}{b}{n}")
    }

    pub fn fill_random_account(&mut self) {
        let code = 1000 + (self.next_rand() % 9000);
        self.username = format!("player_{code}");
        if self.char_name.trim().is_empty() {
            self.char_name = self.generate_random_name();
        }
        self.status_text = format!("已生成新账号「{}」，输入通行密码即可注册创角", self.username);
        self.status_is_error = false;
    }

    pub fn switch_gender(&mut self, next: HeroGender) {
        if self.appearance.gender == next {
            return;
        }
        let mut base = default_appearance_for_gender(next);
        base.hair_color = self.appearance.hair_color.clone();
        base.skin_tone = self.appearance.skin_tone.clone();
        base.eye_color = self.appearance.eye_color.clone();
        self.appearance = sanitize_hero_appearance(&base);
    }

    pub fn randomize_appearance(&mut self) {
        let g = self.appearance.gender;
        let pick_str = |rng: &mut Self, list: &[(&str, &str)]| -> String {
            list[(rng.next_rand() as usize) % list.len()].0.to_string()
        };
        let range = |rng: &mut Self, lo: u8, hi: u8| -> u8 {
            lo + (rng.next_rand() % ((hi - lo + 1) as u64)) as u8
        };
        self.appearance = sanitize_hero_appearance(&HeroAppearance {
            gender: g,
            hair_style: pick_str(self, HAIR_STYLES),
            hair_color: pick_str(self, HAIR_COLORS),
            skin_tone: pick_str(self, SKIN_TONES),
            face_shape: pick_str(self, FACE_SHAPES),
            eye_style: pick_str(self, EYE_STYLES),
            eye_color: pick_str(self, EYE_COLORS),
            brow_style: pick_str(self, BROW_STYLES),
            mouth_style: pick_str(self, MOUTH_STYLES),
            face_width_pct: range(self, 90, 110),
            chin_length_pct: range(self, 92, 110),
            eye_scale_pct: range(self, 90, 116),
            eye_spacing_pct: range(self, 92, 108),
            brow_tilt_pct: range(self, 82, 120),
            lip_hue_idx: if g == HeroGender::Female { range(self, 0, 4) } else { range(self, 0, 1) },
        });
    }

    pub fn submit_login(&mut self, ws_connected: bool, register: bool, outbound: &mut Vec<ClientMsg>) {
        if self.pending.is_some() {
            return;
        }
        if !ws_connected {
            self.status_text = "二进制仙域网关尚未连通，请稍候重试".to_string();
            self.status_is_error = true;
            return;
        }
        let u = self.username.trim().to_string();
        if u.is_empty() {
            self.status_text = "请先输入仙盟账号".to_string();
            self.status_is_error = true;
            return;
        }
        if self.password.is_empty() {
            self.status_text = "请先输入通行密码再踏入仙途".to_string();
            self.status_is_error = true;
            return;
        }
        self.pending = Some(if register { "register" } else { "login" });
        self.pending_since_sec = Some(self.last_frame_sec);
        self.status_is_error = false;
        self.status_text = if register {
            "正在注册仙盟新账号…".to_string()
        } else {
            "正在验证账号并查询角色…".to_string()
        };
        let msg = if register {
            ClientMsg::Register { username: u, password: self.password.clone() }
        } else {
            ClientMsg::Login { username: u, password: self.password.clone() }
        };
        outbound.push(msg);
    }

    pub fn submit_create_wanderer(&mut self, ws_connected: bool, outbound: &mut Vec<ClientMsg>) {
        if self.pending.is_some() {
            return;
        }
        if !ws_connected {
            self.status_text = "二进制仙域网关尚未连通，请稍候重试".to_string();
            self.status_is_error = true;
            return;
        }
        let name = self.char_name.trim().to_string();
        if name.is_empty() {
            self.status_text = "请先为素衣散修起一个仙侠道号".to_string();
            self.status_is_error = true;
            return;
        }
        self.pending = Some("create");
        self.pending_since_sec = Some(self.last_frame_sec);
        self.status_is_error = false;
        self.status_text = format!("正在创建素衣角色「{name}」…");
        outbound.push(ClientMsg::CreateWanderer {
            name,
            appearance: sanitize_hero_appearance(&self.appearance),
        });
    }

    pub fn apply_server_msg(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::LoginOk { has_char, .. } => {
                self.pending = None;
                self.pending_since_sec = None;
                self.status_is_error = false;
                if *has_char {
                    self.status_text = "登录成功，正在加载角色进入天京仙城…".to_string();
                } else {
                    self.stage = AuthStage::CreateWanderer;
                    self.closeup = false;
                    if self.char_name.trim().is_empty() {
                        self.char_name = self.generate_random_name();
                    }
                    self.status_text =
                        "登录成功 · 请定制素衣外观与道号（入城后再择定四大仙门）".to_string();
                }
            }
            ServerMsg::CharSnapshot(_) => {
                self.stage = AuthStage::InGame;
                self.pending = None;
                self.pending_since_sec = None;
                self.status_is_error = false;
            }
            ServerMsg::Error { code, message } => {
                self.pending = None;
                self.pending_since_sec = None;
                self.status_is_error = true;
                self.status_text = message.clone();
                if self.stage == AuthStage::CreateWanderer
                    && matches!(code, GameErrorCode::AuthFailed | GameErrorCode::InvalidToken)
                {
                    self.stage = AuthStage::Login;
                }
            }
            _ => {}
        }
    }
}

/// Render either the Declarative-Skinned Login Modal or the Plain-Robe 3D Wanderer Creator.
pub fn show_auth_creator_overlay(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    ws_connected: bool,
    showcase_yaw_deg: &mut f32,
    outbound: &mut Vec<ClientMsg>,
) {
    show_auth_creator_overlay_with_catalog(
        ctx,
        state,
        None,
        ws_connected,
        state.last_frame_sec,
        showcase_yaw_deg,
        outbound,
    );
}

/// Full-featured entry point passing runtime [`AssetCatalog`] (declarative `assets/ui/*.yaml`) & clock.
pub fn show_auth_creator_overlay_with_catalog(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    now_sec: f64,
    showcase_yaw_deg: &mut f32,
    outbound: &mut Vec<ClientMsg>,
) {
    state.on_frame_tick(now_sec, ws_connected);
    match state.stage {
        AuthStage::InGame => {}
        AuthStage::Login => render_login_modal(ctx, state, catalog, ws_connected, outbound),
        AuthStage::CreateWanderer => {
            render_creator_overlays(ctx, state, catalog, ws_connected, showcase_yaw_deg, outbound);
        }
    }
}
