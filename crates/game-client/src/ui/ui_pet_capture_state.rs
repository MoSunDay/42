//! Pure-functional state model & reducers for Post-Capture 3-Factor Rating Showcase
//! and 「御灵驿站」 Sanctuary Supply / Hourly Spawn History modals.

use std::collections::VecDeque;

use game_data::{Grade, PetRole, PetSkillTier};
use shared_proto::{CharSnapshot, PetRealmSpawnState, PetSnapshot, ServerMsg};

use crate::ui::ui_theme::JADE_HI;

/// One queued post-capture showcase entry received from `ServerMsg::PetCapturedNotice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedPetShowcase {
    pub pet: PetSnapshot,
    pub source: String,
    pub escrowed: bool,
}

/// Compact session history record of hourly guaranteed Bing+ visible spawns on `L01`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HourlySpawnHistoryEntry {
    pub spawn_id: u64,
    pub pet_name: String,
    pub grade: Grade,
    pub rating_score: u16,
    pub status_label: String,
}

/// Persistent UI state for the post-capture showcase modal & 「御灵驿站」 supply window.
#[derive(Debug, Clone, Default)]
pub struct PetCaptureModalState {
    pub queue: VecDeque<CapturedPetShowcase>,
    pub release_confirm_pet_id: Option<u64>,
    pub sanctuary_supply_open: bool,
    pub hourly_history: Vec<HourlySpawnHistoryEntry>,
    pub pending_celebration_sfx: Option<&'static str>,
}

/// Cross-panel UI intent emitted by the capture showcase or sanctuary supply modals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetCaptureUiAction {
    OpenPetWorkbench {
        pet_id: Option<u64>,
        open_fusion_tab: bool,
    },
    OpenPetMarketFilter {
        item_def_id: &'static str,
    },
}

/// Exact `elixir_pet_wash` refund per grade (mirrors server `pet_service::release_pet_tx`).
pub const fn wash_pill_refund_for_grade(grade: Grade) -> u32 {
    match grade {
        Grade::Wu | Grade::Ding => 1,
        Grade::Bing => 3,
        Grade::Yi => 6,
        Grade::Jia => 12,
    }
}

/// High-grade (`丙` / `乙` / `甲`) summons require explicit double confirmation before release.
#[inline]
pub const fn is_high_grade_release_protected(grade: Grade) -> bool {
    matches!(grade, Grade::Bing | Grade::Yi | Grade::Jia)
}

/// Find the lowest unoccupied battle loadout slot in `0..max_slots` (default 20).
pub fn first_free_loadout_slot(char_snap: &CharSnapshot, max_slots: usize) -> Option<u8> {
    let cap = max_slots.min(u8::MAX as usize);
    (0..cap as u8).find(|&slot| !char_snap.pets.iter().any(|p| p.loadout_slot == Some(slot)))
}

/// Color coding distinguishing Low / High / Special pet skills on the showcase card.
pub const fn pet_skill_tier_color(tier: PetSkillTier) -> egui::Color32 {
    match tier {
        PetSkillTier::Low => JADE_HI,
        PetSkillTier::High => egui::Color32::from_rgb(0xC0, 0x84, 0xFC),
        PetSkillTier::Special => egui::Color32::from_rgb(0xFB, 0xBF, 0x24),
    }
}

/// Chinese role label for a captured summon.
pub const fn pet_role_zh(role: PetRole) -> &'static str {
    match role {
        PetRole::SpeedSupport => "配速卡速",
        PetRole::TurtleTank => "龟速血耐",
        PetRole::MagicFinisher => "法攻守尸",
        PetRole::PhysicalBurst => "爆发攻宠",
        PetRole::ShieldGuard => "护盾肉盾",
    }
}

/// Pure reducer synchronizing capture notices & hourly spawn records from `ServerMsg`.
pub fn apply_pet_capture_server_msg(state: &mut PetCaptureModalState, msg: &ServerMsg) {
    match msg {
        ServerMsg::PetCapturedNotice {
            pet,
            source,
            escrowed,
        } => {
            if is_high_grade_release_protected(pet.grade) {
                state.pending_celebration_sfx = Some("sfx_capture_success");
            }
            state.queue.push_back(CapturedPetShowcase {
                pet: pet.clone(),
                source: source.clone(),
                escrowed: *escrowed,
            });
            if *escrowed || source.contains("hourly") {
                upsert_hourly_history(
                    &mut state.hourly_history,
                    HourlySpawnHistoryEntry {
                        spawn_id: pet.pet_id,
                        pet_name: pet.name.clone(),
                        grade: pet.grade,
                        rating_score: pet.rating_score,
                        status_label: "已收归囊中".to_string(),
                    },
                );
            }
        }
        ServerMsg::PetRealmSpawnUpdate {
            spawn: Some(sp), ..
        } => {
            let status_label = match sp.state {
                PetRealmSpawnState::Available => "现身可捕",
                PetRealmSpawnState::Engaged => "激战中",
                PetRealmSpawnState::Captured => "已被收服",
                PetRealmSpawnState::Defeated => "护灵已退",
                PetRealmSpawnState::Expired => "灵气消散",
            };
            upsert_hourly_history(
                &mut state.hourly_history,
                HourlySpawnHistoryEntry {
                    spawn_id: sp.spawn_id,
                    pet_name: sp.pet_name.clone(),
                    grade: sp.grade,
                    rating_score: sp.rating_score,
                    status_label: status_label.to_string(),
                },
            );
        }
        ServerMsg::PetRealmStatus { active_spawns, .. } => {
            for sp in active_spawns {
                let status_label = match sp.state {
                    PetRealmSpawnState::Available => "现身可捕",
                    PetRealmSpawnState::Engaged => "激战中",
                    _ => "已结",
                };
                upsert_hourly_history(
                    &mut state.hourly_history,
                    HourlySpawnHistoryEntry {
                        spawn_id: sp.spawn_id,
                        pet_name: sp.pet_name.clone(),
                        grade: sp.grade,
                        rating_score: sp.rating_score,
                        status_label: status_label.to_string(),
                    },
                );
            }
        }
        _ => {}
    }
}

fn upsert_hourly_history(
    list: &mut Vec<HourlySpawnHistoryEntry>,
    entry: HourlySpawnHistoryEntry,
) {
    if let Some(ex) = list.iter_mut().find(|e| e.spawn_id == entry.spawn_id) {
        *ex = entry;
    } else {
        list.insert(0, entry);
        list.truncate(12);
    }
}
