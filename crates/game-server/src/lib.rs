//! Authoritative game server library entry point for 《仙盟问道》.

pub mod auth;
pub mod challenges;
pub mod config;
pub mod daily;
pub mod db;
pub mod economy;
pub mod five_peaks;
pub mod guild;
pub mod guild_war;
pub mod market;
pub mod net;
pub mod pvp;
pub mod taixu;
pub mod territory_honor;
pub mod tower_convoy;
pub mod war_settlement;
pub mod world;

pub fn server_banner() -> &'static str {
    "xianmeng-game-server v0.1.0"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_banner_non_empty() {
        assert!(server_banner().contains("xianmeng-game-server"));
    }
}
