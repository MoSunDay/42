//! Strongly-typed `server.toml` runtime configuration for `game-server`.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::net::GatewayConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSection {
    pub bind_addr: String,
    pub reconnect_grace_secs: u64,
    pub rate_limit_burst: f64,
    pub rate_limit_per_sec: f64,
    pub max_conns_per_ip: usize,
    pub http_header_timeout_secs: u64,
    pub unauth_first_frame_timeout_secs: u64,
    pub trusted_proxies: Vec<String>,
    pub require_tls: bool,
    pub enforce_map_walkable: bool,
}

impl Default for NetworkSection {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:8080".into(),
            reconnect_grace_secs: 120,
            rate_limit_burst: 60.0,
            rate_limit_per_sec: 40.0,
            max_conns_per_ip: 64,
            http_header_timeout_secs: 5,
            unauth_first_frame_timeout_secs: 10,
            trusted_proxies: Vec::new(),
            require_tls: false,
            enforce_map_walkable: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSection {
    pub db_path: String,
    pub backup_dir: String,
    /// Pure-Rust Turso journal/concurrency mode: `"mvcc"` (default) or `"wal"`.
    pub journal_mode: String,
}

impl Default for StorageSection {
    fn default() -> Self {
        Self {
            db_path: "data/xianmeng.sqlite".into(),
            backup_dir: "backups".into(),
            journal_mode: "mvcc".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HostingSection {
    pub web_root: String,
    pub assets_root: String,
}

impl Default for HostingSection {
    fn default() -> Self {
        Self {
            web_root: "web-client".into(),
            assets_root: "assets".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuildWarSection {
    /// Cron expression documenting weekly guild war schedule (e.g. Saturday 20:00).
    pub schedule_cron: String,
    pub war_epoch_days: u32,
    pub allow_manual_admin_trigger: bool,
    pub admin_token: String,
}

impl Default for GuildWarSection {
    fn default() -> Self {
        Self {
            schedule_cron: "0 20 * * 6".into(),
            war_epoch_days: 7,
            allow_manual_admin_trigger: true,
            admin_token: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingSection {
    pub level: String,
}

impl Default for LoggingSection {
    fn default() -> Self {
        Self {
            level: "info".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthSection {
    pub allow_auto_register_on_login: bool,
    pub rotate_token_on_resume: bool,
}

impl Default for AuthSection {
    fn default() -> Self {
        Self {
            allow_auto_register_on_login: true,
            rotate_token_on_resume: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AnticheatSection {
    /// Rollout mode: `"off"` | `"audit_only"` | `"enforce_cli"` | `"enforce_all"`.
    pub mode: String,
    pub challenge_interval_min_secs: u64,
    pub challenge_interval_max_secs: u64,
    pub challenge_timeout_secs: u64,
    pub revoked_build_ids: Vec<String>,
}

impl Default for AnticheatSection {
    fn default() -> Self {
        Self {
            mode: "audit_only".into(),
            challenge_interval_min_secs: 12,
            challenge_interval_max_secs: 28,
            challenge_timeout_secs: 6,
            revoked_build_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub network: NetworkSection,
    pub storage: StorageSection,
    pub hosting: HostingSection,
    pub guild_war: GuildWarSection,
    pub logging: LoggingSection,
    pub auth: AuthSection,
    pub anticheat: AnticheatSection,
}

impl ServerConfig {
    pub fn from_toml_str(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| format!("failed to parse server.toml: {e}"))
    }

    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let p = path.as_ref();
        let text = std::fs::read_to_string(p)
            .map_err(|e| format!("failed to read {}: {e}", p.display()))?;
        Self::from_toml_str(&text)
    }

    /// Resolve relative paths against `base_dir` (e.g., the directory containing `server.toml`)
    /// and construct a runnable `GatewayConfig`.
    pub fn to_gateway_config(&self, base_dir: &Path) -> Result<GatewayConfig, String> {
        let bind_addr: SocketAddr = self
            .network
            .bind_addr
            .parse()
            .map_err(|e| format!("invalid bind_addr '{}': {e}", self.network.bind_addr))?;

        let resolve = |raw: &str| -> Option<PathBuf> {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let p = PathBuf::from(trimmed);
            Some(if p.is_absolute() { p } else { base_dir.join(p) })
        };

        let db_path = if self.storage.db_path.trim() == ":memory:" {
            None
        } else {
            resolve(&self.storage.db_path)
        };
        let backup_dir = resolve(&self.storage.backup_dir).unwrap_or_else(|| base_dir.join("backups"));
        let web_root = resolve(&self.hosting.web_root);
        let assets_root = resolve(&self.hosting.assets_root);
        let env_admin_token = std::env::var("XIANMENG_ADMIN_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let cfg_admin_token = (!self.guild_war.admin_token.trim().is_empty())
            .then(|| self.guild_war.admin_token.trim().to_string());
        let admin_token = if self.guild_war.allow_manual_admin_trigger {
            env_admin_token.or(cfg_admin_token)
        } else {
            None
        };

        let mut trusted_proxies = Vec::with_capacity(self.network.trusted_proxies.len());
        for raw in &self.network.trusted_proxies {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let ip: std::net::IpAddr = trimmed
                .parse()
                .map_err(|e| format!("invalid trusted_proxies IP '{trimmed}': {e}"))?;
            trusted_proxies.push(ip);
        }

        Ok(GatewayConfig {
            bind_addr,
            web_root,
            assets_root,
            db_path,
            db_journal_mode: crate::db::DbJournalMode::from_str_flex(&self.storage.journal_mode),
            backup_dir,
            admin_token,
            allow_auto_register_on_login: self.auth.allow_auto_register_on_login,
            reconnect_grace: Duration::from_secs(self.network.reconnect_grace_secs.max(5)),
            rate_limit_burst: self.network.rate_limit_burst.max(10.0),
            rate_limit_per_sec: self.network.rate_limit_per_sec.max(5.0),
            enforce_map_walkable: self.network.enforce_map_walkable,
            rotate_token_on_resume: self.auth.rotate_token_on_resume,
            max_conns_per_ip: self.network.max_conns_per_ip,
            http_header_timeout: Duration::from_secs(self.network.http_header_timeout_secs.max(1)),
            unauth_first_frame_timeout: Duration::from_secs(
                self.network.unauth_first_frame_timeout_secs.max(2),
            ),
            trusted_proxies,
            require_tls: self.network.require_tls,
            shield_mode: parse_shield_mode(&self.anticheat.mode),
            shield_build_key: xian_shield_wire::SecretKey32::from_env(
                xian_shield_wire::ENV_BUILD_AUTH_KEY_HEX,
            )
            .ok(),
            shield_challenge_min_ms: self.anticheat.challenge_interval_min_secs.max(1) * 1_000,
            shield_challenge_max_ms: self
                .anticheat
                .challenge_interval_max_secs
                .max(self.anticheat.challenge_interval_min_secs.max(1))
                * 1_000,
            shield_challenge_timeout_ms: self.anticheat.challenge_timeout_secs.max(1) * 1_000,
            shield_revoked_build_ids: self.anticheat.revoked_build_ids.clone(),
        })
    }
}

pub fn parse_shield_mode(raw: &str) -> xian_shield_wire::ShieldPolicyMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "disabled" => xian_shield_wire::ShieldPolicyMode::Off,
        "audit" | "audit_only" => xian_shield_wire::ShieldPolicyMode::AuditOnly,
        "enforce_cli" | "cli" => xian_shield_wire::ShieldPolicyMode::EnforceCli,
        "enforce_all" | "all" => xian_shield_wire::ShieldPolicyMode::EnforceAll,
        _ => xian_shield_wire::ShieldPolicyMode::AuditOnly,
    }
}
