//! Shared Client-Server binary wire protocol (`wasm32-unknown-unknown` & Native compatible).

pub mod battle;
pub mod errors;
pub mod framing;
pub mod messages;
pub mod types;

pub use battle::*;
pub use errors::*;
pub use framing::*;
pub use messages::*;
pub use types::*;
