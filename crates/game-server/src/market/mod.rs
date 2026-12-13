//! Unified Bing+ (`Grade::Bing | Grade::Yi | Grade::Jia`) Market / Auction House,
//! 天京仙城 (`M01`) Stalls, and Two-Phase Dual-Lock P2P Direct Trading.
//!
//! Powered strictly by canonical `ItemDefId` + 52-bit `ItemUid` domain tags and
//! `game_core::evaluate_tradable` (zero 3-table blind scans, zero 7-way hardcoded enums).

pub mod gate;
pub mod listing;
pub mod p2p;
pub mod query;
pub mod settlement;
pub mod stall;

pub use gate::{
    assert_item_tradeable, assert_pet_tradeable, resolve_uid_domain_o1, verify_uid_domain,
    MarketListTarget,
};
pub use listing::MarketService;
pub use p2p::{P2pOfferItem, P2pTradeManager};
pub use query::{MarketCategory, MarketQueryFilter};
pub use stall::{StallManager, StallView};
