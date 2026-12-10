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
}

impl Default for NetworkSection {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:8080".into(),
            reconnect_grace_secs: 120,
            rate_limit_burst: 60.0,
            rate_limit_per_sec: 40.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSection {
    pub db_path: String,
    pub backup_dir: String,
}

impl Default for StorageSection {
    fn default() -> Self {
        Self {
            db_path: "data/xianmeng.sqlite".into(),
            backup_dir: "backups".into(),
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
            admin_token: "xianmeng-local-admin".into(),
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
}

impl Default for AuthSection {
    fn default() -> Self {
        Self {
            allow_auto_register_on_login: true,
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
        let admin_token = if self.guild_war.allow_manual_admin_trigger
            && !self.guild_war.admin_token.trim().is_empty()
        {
            Some(self.guild_war.admin_token.trim().to_string())
        } else {
            None
        };

        Ok(GatewayConfig {
            bind_addr,
            web_root,
            assets_root,
            db_path,
            backup_dir,
            admin_token,
            allow_auto_register_on_login: self.auth.allow_auto_register_on_login,
            reconnect_grace: Duration::from_secs(self.network.reconnect_grace_secs.max(5)),
            rate_limit_burst: self.network.rate_limit_burst.max(10.0),
            rate_limit_per_sec: self.network.rate_limit_per_sec.max(5.0),
        })
    }
}
