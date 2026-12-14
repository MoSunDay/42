//! Types, suspicious signal ring, battle labels, and summary formatters for `battle_vigor`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use shared_proto::{LifeServerEvent, ServerMsg};
use xianlife::ports::{BattleKind, BattleVigorOutcome};

use crate::db::now_unix_ms;

static ACTIVITY_BATTLE_ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// Suspicious PVP win-trade / quick-retreat vigor signal forwarded to `BusinessAnticheatGuard`.
#[derive(Debug, Clone)]
pub struct SuspiciousVigorSignal {
    pub battle_id: u64,
    pub char_id: u64,
    pub opponent_char_id: Option<u64>,
    pub same_opp_wins_24h: u32,
    pub quick_retreat: bool,
    pub battle_kind: String,
}

static SUSPICIOUS_SIGNALS: OnceLock<Mutex<Vec<SuspiciousVigorSignal>>> = OnceLock::new();

pub(super) fn push_suspicious_signal(sig: SuspiciousVigorSignal) {
    let buf = SUSPICIOUS_SIGNALS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = buf.lock() {
        if guard.len() >= 1024 {
            guard.drain(..256);
        }
        guard.push(sig);
    }
}

/// Drain pending suspicious vigor alerts so the gateway can record anti-cheat risk scores.
pub fn drain_suspicious_vigor_signals() -> Vec<SuspiciousVigorSignal> {
    let buf = SUSPICIOUS_SIGNALS.get_or_init(|| Mutex::new(Vec::new()));
    buf.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default()
}

/// Authoritative batch input describing one finished battle across all human participants.
#[derive(Debug, Clone)]
pub struct BattleVigorBatch {
    pub battle_id: u64,
    pub battle_kind: BattleKind,
    pub total_turns: u16,
    pub loser_retreated: bool,
    pub winners: Vec<u64>,
    pub losers: Vec<u64>,
}

/// Per-character settlement result returned by the unified battle vigor bus.
#[derive(Debug, Clone)]
pub struct SettledCharVigor {
    pub char_id: u64,
    pub won: bool,
    pub outcome: BattleVigorOutcome,
    pub reason: String,
    pub summary_line: String,
    pub max_vigor: u32,
}

/// Allocate a collision-free battle ID for PVE/activity fights that do not own a global PVP battle ID.
pub fn allocate_activity_battle_id(kind_tag: u64, char_id: u64) -> u64 {
    let seq = ACTIVITY_BATTLE_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts_part = ((now_unix_ms().max(0) as u64) & 0x000F_FFFF) << 24;
    let tag_part = (kind_tag & 0xFF) << 44;
    let char_mix = (char_id & 0xFF) << 16;
    0x4000_0000_0000_0000u64 | tag_part | ts_part | char_mix | (seq & 0xFFFF)
}

/// Canonical persistence key for `life_vigor_logs.battle_kind`.
pub const fn battle_kind_key(kind: BattleKind) -> &'static str {
    match kind {
        BattleKind::GuildWar => "guild_war",
        BattleKind::SpiritConvoyPvp => "spirit_convoy_pvp",
        BattleKind::PvpWild => "pvp_wild",
        BattleKind::HexagramTrials => "hexagram_trials",
        BattleKind::StarMansions => "star_mansions",
        BattleKind::FivePeaksPurge => "five_peaks_purge",
        BattleKind::TaixuLabyrinth => "taixu_labyrinth",
        BattleKind::NineHeavensTower => "nine_heavens_tower",
        BattleKind::DaoSparring => "dao_sparring",
        BattleKind::InteractivePve => "interactive_pve",
        BattleKind::PetRealmAmbush => "pet_realm_ambush",
        BattleKind::PetRealmHourlyBoss => "pet_realm_hourly_boss",
    }
}

/// Guofeng human-readable battle label for combat settlement summaries.
pub const fn battle_kind_label(kind: BattleKind) -> &'static str {
    match kind {
        BattleKind::GuildWar => "帮派领地战",
        BattleKind::SpiritConvoyPvp => "灵舟护航对决",
        BattleKind::PvpWild => "野外切磋争夺",
        BattleKind::HexagramTrials => "天罡八卦试炼",
        BattleKind::StarMansions => "二十八宿试炼",
        BattleKind::FivePeaksPurge => "五岳诛邪",
        BattleKind::TaixuLabyrinth => "太虚秘境",
        BattleKind::NineHeavensTower => "九重问道塔",
        BattleKind::DaoSparring => "论道演武",
        BattleKind::InteractivePve => "实战切磋",
        BattleKind::PetRealmAmbush => "万灵栖境暗雷",
        BattleKind::PetRealmHourlyBoss => "万灵栖境整点明雷",
    }
}

/// Pure helper converting one `SettledCharVigor` into a ready-to-push `ServerMsg`.
pub fn to_vigor_changed_msg(entry: &SettledCharVigor) -> ServerMsg {
    ServerMsg::Life(LifeServerEvent::VigorChanged {
        delta: entry.outcome.actual_delta,
        current_vigor: entry.outcome.next_state.current_vigor,
        max_vigor: entry.max_vigor,
        reason: entry.reason.clone(),
        capped_at_max: entry.outcome.capped_at_max,
    })
}

pub(super) fn format_summary_line(
    kind: BattleKind,
    won: bool,
    outcome: &BattleVigorOutcome,
    max_vigor: u32,
) -> (String, String) {
    let label = battle_kind_label(kind);
    let reason = if won {
        format!("{label}获胜")
    } else {
        format!("{label}战败")
    };
    let line = if won {
        if outcome.capped_at_max && outcome.actual_delta == 0 {
            format!(
                "{reason}：精力已达上限（{}/{max_vigor}，可凝炼「凝精灵符」上架商会）",
                outcome.next_state.current_vigor
            )
        } else {
            format!(
                "{reason}：精力 +{}（当前 {}/{max_vigor}）",
                outcome.actual_delta, outcome.next_state.current_vigor
            )
        }
    } else {
        format!(
            "{reason}：精力 {}（当前 {}/{max_vigor}）",
            outcome.actual_delta, outcome.next_state.current_vigor
        )
    };
    (reason, line)
}

