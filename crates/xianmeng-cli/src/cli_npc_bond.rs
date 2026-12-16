//! CLI subcommands for XianBond humanized safe-zone NPC relationships, random events (incl. PK),
//! spirit-tea gifting, and affinity-gated party recruitment (`xianmeng-cli npc ...`).

use clap::Subcommand;

/// Structured XianBond perception & interaction commands for Agents.
#[derive(Debug, Subcommand)]
pub enum NpcAction {
    /// Query all 63 humanized safe-zone NPCs, daily 10-talk counter, and player-aligned TianGan rating
    Roster,
    /// Inspect one humanized NPC's fixed sect, appearance, fixed summon pet, affinity & invite rate
    Inspect {
        #[arg(long)]
        npc_id: String,
    },
    /// Conduct daily social dialogue with a humanized NPC (consumes 1/10 daily distinct NPC quota)
    Talk {
        #[arg(long)]
        npc_id: String,
    },
    /// Respond to an active NPC dialogue random event (`--choice 1` accepts PK / primary choice)
    Respond {
        #[arg(long)]
        event_id: u64,
        #[arg(long)]
        choice: u8,
    },
    /// Offer once-per-day spirit tea gift (100 silver -> +24 affinity)
    Gift {
        #[arg(long)]
        npc_id: String,
    },
    /// Invite a humanized NPC into your party (affinity-gated: <50 0%, >=300 100% guaranteed)
    Invite {
        #[arg(long)]
        npc_id: String,
    },
    /// Dismiss a recruited humanized NPC companion from your party
    Dismiss {
        #[arg(long)]
        npc_id: String,
    },
}
