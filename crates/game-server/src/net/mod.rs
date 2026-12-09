//! Unified Tokio HTTP + RFC 6455 WebSocket Binary Gateway & Session Manager.

pub mod gateway;
pub mod rfc6455;
pub mod session;

pub use gateway::{GatewayConfig, GatewayState, RunningGateway, WsBinaryClient};
pub use rfc6455::{compute_ws_accept_key, WsError, WsFrame, WsOpcode};
pub use session::{OutboundCommand, SessionManager, SessionRecord, TokenBucket};
