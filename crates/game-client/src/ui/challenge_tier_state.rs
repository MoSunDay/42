//! Pure state & reducer functions for XianTier NPC star dialogues, records, and live battle badges.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{
    ChallengeDialogueOfferView, ChallengeStarRecordView, ChallengeTierCommand,
    ChallengeTierServerEvent, ClientMsg, ServerMsg,
};

use crate::ui::ui_theme::EMBER_HI;

/// Active live-battle star metadata hydrated from `BattleTierAssigned` (consumed by battle HUD).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBattleTierBadge {
    pub battle_id: u64,
    pub kind: DialogueChallengeKind,
    pub star: ChallengeStar,
    pub tiangan_label: String,
    pub equip_summary: String,
    pub gem_level: u8,
    pub burn_active: bool,
    pub pet_summary: String,
    pub silver_mult_bps: u32,
    pub material_qty_mult_bps: u32,
    pub extra_roll_summary: String,
}

/// Pure data state for NPC star challenge dialogues, star clear records & battle HUD badges.
#[derive(Debug, Clone)]
pub struct ChallengeDialogueUiState {
    pub active_offer: Option<ChallengeDialogueOfferView>,
    pub selected_star: ChallengeStar,
    pub interactive_mode: bool,
    pub star_records: Vec<ChallengeStarRecordView>,
    pub active_battle_tier: Option<ActiveBattleTierBadge>,
    pub first_clear_toast: Option<(String, Vec<String>, f32)>,
    pub pending_sfx_id: Option<&'static str>,
}

impl Default for ChallengeDialogueUiState {
    fn default() -> Self {
        Self {
            active_offer: None,
            selected_star: ChallengeStar::Star3Ding,
            interactive_mode: true,
            star_records: Vec::new(),
            active_battle_tier: None,
            first_clear_toast: None,
            pending_sfx_id: None,
        }
    }
}

/// Pure reducer applying incoming `ServerMsg::ChallengeTier(..)` & `BattleEnd` events into UI state.
pub fn apply_challenge_tier_server_msg(state: &mut ChallengeDialogueUiState, msg: &ServerMsg) {
    match msg {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(offer)) => {
            state.selected_star = offer.recommended_star;
            state.interactive_mode = !offer.multi_stage_lock
                && !(offer.kind == DialogueChallengeKind::PetRealmHourlyBoss && offer.spawn_id.is_some());
            state.active_offer = Some((**offer).clone());
        }
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords { records }) => {
            state.star_records = records.clone();
        }
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
            battle_id,
            kind,
            star,
            tiangan_label,
            equip_summary,
            gem_level,
            burn_active,
            pet_summary,
            silver_mult_bps,
            material_qty_mult_bps,
            extra_roll_summary,
        }) => {
            state.active_battle_tier = Some(ActiveBattleTierBadge {
                battle_id: *battle_id,
                kind: *kind,
                star: *star,
                tiangan_label: tiangan_label.clone(),
                equip_summary: equip_summary.clone(),
                gem_level: *gem_level,
                burn_active: *burn_active,
                pet_summary: pet_summary.clone(),
                silver_mult_bps: *silver_mult_bps,
                material_qty_mult_bps: *material_qty_mult_bps,
                extra_roll_summary: extra_roll_summary.clone(),
            });
            state.active_offer = None;
        }
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::FirstClearMilestone {
            title_banner,
            bonus_summary,
            ..
        }) => {
            state.first_clear_toast = Some((title_banner.clone(), bonus_summary.clone(), 6.5));
        }
        ServerMsg::BattleEnd { .. } => {
            state.active_battle_tier = None;
        }
        _ => {}
    }
}

/// Pure helper updating `selected_star` if `star` is unlocked in the active offer.
pub fn select_challenge_star(state: &mut ChallengeDialogueUiState, star: ChallengeStar) -> bool {
    let unlocked = state
        .active_offer
        .as_ref()
        .is_some_and(|o| o.options.iter().any(|opt| opt.star == star && opt.unlocked));
    if unlocked {
        state.selected_star = star;
        state.pending_sfx_id = Some(star_tier_sfx_asset_id(star));
    }
    unlocked
}

/// Pure builder producing the authoritative `ClientMsg::ChallengeTier(StartChallenge { .. })` packet.
pub fn build_start_challenge_msg(state: &ChallengeDialogueUiState) -> Option<ClientMsg> {
    let offer = state.active_offer.as_ref()?;
    Some(ClientMsg::ChallengeTier(
        ChallengeTierCommand::StartChallenge {
            kind: offer.kind,
            star: Some(state.selected_star),
            map_id: offer.map_id.clone(),
            spawn_id: offer.spawn_id,
            floor: offer.floor,
            interactive: state.interactive_mode,
        },
    ))
}

/// Advance the first-clear honor banner timer without side effects.
pub fn tick_challenge_tier_toast(state: &mut ChallengeDialogueUiState, dt_secs: f32) {
    if let Some((_, _, rem)) = &mut state.first_clear_toast {
        *rem -= dt_secs.max(0.0);
        if *rem <= 0.0 {
            state.first_clear_toast = None;
        }
    }
}

/// Canonical accent color for each star tier (`1★ 戊-` .. `7★ 甲+`).
pub const fn star_tier_accent(star: ChallengeStar) -> egui::Color32 {
    match star {
        ChallengeStar::Star1WuMinus => egui::Color32::from_rgb(154, 150, 140),
        ChallengeStar::Star2Wu => egui::Color32::from_rgb(184, 145, 96),
        ChallengeStar::Star3Ding => egui::Color32::from_rgb(108, 168, 226),
        ChallengeStar::Star4Bing => egui::Color32::from_rgb(52, 211, 153),
        ChallengeStar::Star5Yi => egui::Color32::from_rgb(192, 132, 252),
        ChallengeStar::Star6Jia => egui::Color32::from_rgb(251, 191, 36),
        ChallengeStar::Star7JiaPlus => EMBER_HI,
    }
}

/// Pure classifier mapping a world NPC marker label + active map into its `DialogueChallengeKind`.
/// Returns `None` for non-challenge utility NPCs (forge, merchant, pet master, sect master, guild).
pub fn classify_npc_challenge_kind(
    label: &str,
    active_map_id: &str,
) -> Option<DialogueChallengeKind> {
    if label.contains("铁匠")
        || label.contains("打造")
        || label.contains("工坊")
        || label.contains("钱庄")
        || label.contains("交易")
        || label.contains("坊市")
        || label.contains("帮战")
        || label.contains("师尊")
        || label.contains("掌门")
    {
        return None;
    }
    if label.contains("星宿") || label.contains("星官") || label.contains("七宿") {
        return Some(DialogueChallengeKind::StarMansion);
    }
    if label.contains("六十四卦") || label.contains("卦尊") || label.contains("卦主") || label.contains("卦石碑") {
        return Some(DialogueChallengeKind::HexagramTrial);
    }
    if label.contains("五岳") || label.contains("诛邪") || label.contains("镇厄") {
        return Some(DialogueChallengeKind::FivePeaksPurge);
    }
    if label.contains("太虚") || label.contains("秘境") || label.contains("守镜") {
        return Some(DialogueChallengeKind::TaixuLabyrinth);
    }
    if label.contains("问道塔") || label.contains("守塔") || label.contains("九重") || label.contains("镇妖") {
        return Some(DialogueChallengeKind::NineHeavensTower);
    }
    if label.contains("演武") || label.contains("切磋") || label.contains("论道") || label.contains("比武") {
        return Some(DialogueChallengeKind::DaoSparring);
    }
    if label.contains("明雷") || label.contains("护灵") || label.contains("百兽灵渊") {
        return Some(DialogueChallengeKind::PetRealmHourlyBoss);
    }
    match active_map_id {
        "B01" => Some(DialogueChallengeKind::StarMansion),
        "B02" => Some(DialogueChallengeKind::HexagramTrial),
        _ => None,
    }
}

/// Pure helper resolving an authoritative legal `map_id` for `OpenDialogue` from any UI trigger.
pub fn default_dialogue_map_for_kind(kind: DialogueChallengeKind, current_map_id: &str) -> String {
    match kind {
        DialogueChallengeKind::StarMansion => match current_map_id {
            "M02" | "M03" | "M04" | "M05" | "M06" | "M07" | "M08" | "M09" | "B01" => {
                current_map_id.to_string()
            }
            _ => "B01".to_string(),
        },
        DialogueChallengeKind::HexagramTrial => match current_map_id {
            "M06" | "M07" | "M08" | "M09" | "M10" | "B02" => current_map_id.to_string(),
            _ => "B02".to_string(),
        },
        DialogueChallengeKind::FivePeaksPurge => "M01".to_string(),
        DialogueChallengeKind::TaixuLabyrinth => match current_map_id {
            "M01" | "M02" => current_map_id.to_string(),
            _ => "M01".to_string(),
        },
        DialogueChallengeKind::NineHeavensTower | DialogueChallengeKind::DaoSparring => {
            "M01".to_string()
        }
        DialogueChallengeKind::PetRealmHourlyBoss => "L01".to_string(),
    }
}

/// Build an authoritative `ClientMsg::ChallengeTier(OpenDialogue { .. })` packet.
pub fn build_open_dialogue_msg(
    kind: DialogueChallengeKind,
    current_map_id: &str,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> ClientMsg {
    ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind,
        map_id: default_dialogue_map_for_kind(kind, current_map_id),
        spawn_id,
        floor,
    })
}

/// Canonical XianForge procedural UI seal blueprint ID for each star tier (`1★ 戊-` .. `7★ 甲+`).
pub const fn star_tier_icon_asset_id(star: ChallengeStar) -> &'static str {
    match star {
        ChallengeStar::Star1WuMinus => "ui_star_tier_wu_minus",
        ChallengeStar::Star2Wu => "ui_star_tier_wu",
        ChallengeStar::Star3Ding => "ui_star_tier_ding",
        ChallengeStar::Star4Bing => "ui_star_tier_bing",
        ChallengeStar::Star5Yi => "ui_star_tier_yi",
        ChallengeStar::Star6Jia => "ui_star_tier_jia",
        ChallengeStar::Star7JiaPlus => "ui_star_tier_jia_plus",
    }
}

/// Canonical XianForge procedural SFX blueprint ID played on star selection / `7★ 甲+` gong launch.
pub const fn star_tier_sfx_asset_id(star: ChallengeStar) -> &'static str {
    xianforge_core::audio::resolve_star_tier_sfx(star.as_u8())
}

/// Drain any pending star-tier procedural SFX cue emitted by UI selection.
pub fn take_pending_challenge_sfx(state: &mut ChallengeDialogueUiState) -> Option<&'static str> {
    state.pending_sfx_id.take()
}
