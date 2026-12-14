//! Wire protocol types for the dedicated Pet Progression Realm (`L01` 万灵栖境).

use game_data::Grade;
use serde::{Deserialize, Serialize};

/// Lifecycle state of an hourly guaranteed Bing+ visible spawn (明雷) on `L01`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetRealmSpawnState {
    Available,
    Engaged,
    Captured,
    Defeated,
    Expired,
}

/// Public map-level view of an hourly visible Bing+ summon encounter (明雷).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetRealmSpawnView {
    pub spawn_id: u64,
    pub wave_hour_epoch: u64,
    pub archetype_id: String,
    pub pet_name: String,
    pub asset_id: String,
    pub grade: Grade,
    pub rating_score: u16,
    pub pos_x: u16,
    pub pos_y: u16,
    pub state: PetRealmSpawnState,
    #[serde(default)]
    pub engaged_by_name: Option<String>,
    pub expires_at_ms: u64,
}

/// Capturable wild summon metadata carried inside `BattlePetMeta.wild_capture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildCaptureMeta {
    pub capturable: bool,
    pub is_hourly_boss: bool,
    pub archetype_id: String,
    #[serde(default)]
    pub revealed_grade: Option<Grade>,
    #[serde(default)]
    pub revealed_rating_score: Option<u16>,
    pub skill_count: u8,
    pub escrow_locked: bool,
}
