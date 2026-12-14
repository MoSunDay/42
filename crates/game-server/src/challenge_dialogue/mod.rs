//! Unified NPC dialogue-challenge offer orchestration & authoritative entry guards (`crates/xiantier`).
//!
//! Single source of truth consumed by the WebSocket gateway, game-client dialogue modal,
//! xianmeng-cli `challenge offer`, and Agent Fleet planners.

pub mod guard;
pub mod offer;
pub mod records;

pub use guard::{
    map_display_name, validate_challenge_launch, validate_dialogue_entry, validate_selected_star,
    DialogueGuardError,
};
pub use offer::{
    build_dialogue_offer, query_all_star_records, query_star_record, DialogueOfferInput,
};
pub use records::{record_challenge_star_clear, record_challenge_star_clear_in_tx, StarClearOutcome};
