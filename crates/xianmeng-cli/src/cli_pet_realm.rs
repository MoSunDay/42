//! CLI subcommands & pure parsers for `L01` Pet Progression Realm (万灵栖境)
//! and atomic in-battle pet capture commands (`xianmeng pet-realm ...`, `xianmeng battle capture ...`).

use clap::Subcommand;
use shared_proto::{BattleSide, UnitRef};

/// Atomic Pet Progression Realm (`L01` 万灵栖境) inspection, patrol & hourly spawn challenge commands.
#[derive(Debug, Subcommand)]
pub enum PetRealmAction {
    /// Inspect live `L01` hourly Bing+ spawns, countdown, lure timer, step aura & capture tool stocks
    Status,
    /// Teleport directly into `L01` (万灵栖境·百兽灵渊) and return hydrated Pet Realm status
    Enter,
    /// Burn 1 `item_pet_lure_incense` inside `L01` (+20% wild summon chance for 30 minutes)
    #[command(name = "use-lure", alias = "use_lure")]
    UseLure,
    /// Walk a compliant non-oscillating patrol circuit inside `L01` until hidden encounter or `--steps`
    Patrol {
        /// Maximum compliant walking steps to take (default: 18)
        #[arg(long, default_value_t = 18)]
        steps: u16,
        /// Base pacing delay per step in ms (organic jitter added automatically; default: 120ms)
        #[arg(long, default_value_t = 120)]
        step_delay_ms: u64,
    },
    /// Approach and engage an active hourly guaranteed Bing+ visible spawn on `L01`
    Engage {
        /// Target hourly spawn ID from `pet-realm status`
        #[arg(long)]
        spawn_id: u64,
    },
}

/// Atomic turn-based battle commands (including manual `CapturePet` submission).
#[derive(Debug, Subcommand)]
pub enum BattleAction {
    /// Submit `TurnCommand::CapturePet` against a capturable wild summon in an active Pet Realm battle
    Capture {
        #[arg(long)]
        battle_id: u64,
        #[arg(long)]
        turn: u16,
        /// Target unit in `side:slot` format (e.g. `team_b:5`, `b:5`, `enemy:5`)
        #[arg(long)]
        target: String,
        /// Optional capture tool item ID (`item_pet_capture_rope` | `item_pet_capture_jade_net`; omit for barehand)
        #[arg(long)]
        tool: Option<String>,
    },
}

/// Pure parser for `<side>:<slot>` unit references (`team_a:0`, `team_b:5`, `a:0`, `b:5`, `enemy:5`, `ally:0`).
pub fn parse_unit_ref(raw: &str) -> Result<UnitRef, String> {
    let norm = raw.trim().to_ascii_lowercase();
    let (side_s, slot_s) = norm
        .split_once(':')
        .ok_or_else(|| format!("invalid --target '{raw}' (expected side:slot, e.g. team_b:5)"))?;
    let side = match side_s {
        "team_a" | "teama" | "a" | "ally" => BattleSide::TeamA,
        "team_b" | "teamb" | "b" | "enemy" => BattleSide::TeamB,
        other => {
            return Err(format!(
                "invalid target side '{other}' (use team_a|team_b|a|b|ally|enemy)"
            ));
        }
    };
    let slot: u8 = slot_s
        .parse()
        .map_err(|_| format!("invalid target slot '{slot_s}' (expected 0..9)"))?;
    if slot > 9 {
        return Err(format!("target slot {slot} out of valid range 0..=9"));
    }
    Ok(UnitRef { side, slot })
}
