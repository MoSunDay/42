//! Modularized 「九重问道塔试炼」 (`tower`) and 「PVP 灵舟护航 / 劫舟」 (`convoy`).

mod convoy;
mod tower;
mod tower_battle;

use game_data::GemKind;

pub const TOWER_MAX_FLOOR: u8 = 50;
pub const CONVOY_DEFAULT_TIMEOUT_MS: i64 = 180_000; // 3 minutes

pub use convoy::{ActiveConvoy, ConvoySettlement, ConvoyStatus, SpiritConvoyManager};
pub use tower::{NineHeavensTowerManager, TowerClearOutcome};

pub(super) fn gem_def_id(kind: GemKind, level: u8) -> String {
    let prefix = match kind {
        GemKind::Chiyang => "chiyang",
        GemKind::Xuanling => "xuanling",
        GemKind::Xuantie => "xuantie",
        GemKind::Biyu => "biyu",
        GemKind::Liufeng => "liufeng",
        GemKind::Changsheng => "changsheng",
    };
    format!("gem_{prefix}_lv{level:02}")
}

pub(super) fn convoy_exclusive_gem(map_id: &str) -> GemKind {
    match map_id {
        "M06" => GemKind::Chiyang,  // 苍莽剑冢 -> 赤阳石
        "M07" => GemKind::Xuanling, // 雷泽古墟 -> 玄灵珠
        "M08" => GemKind::Liufeng,  // 昆仑冰原 -> 流风石
        "M09" => GemKind::Chiyang,  // 赤焰火山 -> 赤阳石
        _ => GemKind::Liufeng,      // 幽冥裂谷 -> 流风石
    }
}

