//! Pure-Rust Native + WASM `egui 0.36` XianBond UI suite:
//! - Humanized NPC Interaction & Random Event / PK Modal (`modal.rs`)
//! - Full 63-NPC Safe-Zone Bond Roster with filters & Auto-Navigate (`roster.rs`)
//! - Pure functional state reducer (`state.rs`)

pub mod modal;
pub mod roster;
pub mod state;

pub use modal::{show_npc_bond_modal, NpcModalAction};
pub use roster::{show_npc_roster_window, NpcRosterAction};
pub use state::{apply_npc_bond_server_msg, NpcBondUiState};
