//! Pure-functional remembered-account credential store (WASM `localStorage` + Native JSON).
//!
//! Security & architectural invariants:
//! - NEVER stores plaintext passwords; persists ONLY server-issued revocable `remember_token`
//!   secrets alongside display metadata (`username`, `last_char_name`, `last_sect_zh`).
//! - All state mutations are pure functions returning a new `RememberedAccountStore`, capped at
//!   `MAX_REMEMBERED_ACCOUNTS = 10` entries sorted by `last_login_ms` descending.
//! - Provides `pick_next_unused_account` so built-in multi-tab (up to 5-box) windows automatically
//!   suggest the next remembered account not currently active in another tab.

use serde::{Deserialize, Serialize};

pub const REMEMBERED_ACCOUNTS_SCHEMA_VERSION: u32 = 1;
pub const REMEMBERED_ACCOUNTS_STORAGE_KEY: &str = "xianmeng.remembered_accounts.v1";
pub const MAX_REMEMBERED_ACCOUNTS: usize = 10;

fn default_schema_version() -> u32 {
    REMEMBERED_ACCOUNTS_SCHEMA_VERSION
}

fn default_remember_enabled() -> bool {
    true
}

/// One persisted remembered-account slot (strictly zero `password` field).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedAccountEntry {
    pub username: String,
    #[serde(default)]
    pub remember_token: String,
    #[serde(default)]
    pub expires_at_ms: i64,
    #[serde(default)]
    pub last_char_name: Option<String>,
    #[serde(default)]
    pub last_sect_zh: Option<String>,
    #[serde(default)]
    pub last_login_ms: i64,
}

/// Multi-account remembered credential catalog persisted locally per browser/workstation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedAccountStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_remember_enabled")]
    pub remember_enabled: bool,
    #[serde(default)]
    pub last_username: Option<String>,
    #[serde(default)]
    pub accounts: Vec<RememberedAccountEntry>,
}

impl Default for RememberedAccountStore {
    fn default() -> Self {
        Self {
            schema_version: REMEMBERED_ACCOUNTS_SCHEMA_VERSION,
            remember_enabled: true,
            last_username: None,
            accounts: Vec::new(),
        }
    }
}

/// Current wall-clock Unix epoch milliseconds (works identically on WASM & Native).
pub fn current_unix_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

/// Returns `true` if `entry` holds a non-empty, unexpired remember token at `now_ms`.
pub fn has_usable_token(entry: &RememberedAccountEntry, now_ms: i64) -> bool {
    let tok = entry.remember_token.trim();
    if tok.is_empty() {
        return false;
    }
    entry.expires_at_ms <= 0 || entry.expires_at_ms > now_ms
}

fn normalize_store(mut store: RememberedAccountStore) -> RememberedAccountStore {
    store.schema_version = REMEMBERED_ACCOUNTS_SCHEMA_VERSION;
    let mut deduped: Vec<RememberedAccountEntry> = Vec::with_capacity(store.accounts.len());
    for mut item in store.accounts {
        item.username = item.username.trim().to_string();
        item.remember_token = item.remember_token.trim().to_string();
        if item.username.is_empty() {
            continue;
        }
        if let Some(pos) = deduped.iter().position(|e| e.username == item.username) {
            if item.last_login_ms >= deduped[pos].last_login_ms {
                deduped[pos] = item;
            }
        } else {
            deduped.push(item);
        }
    }
    deduped.sort_by(|a, b| {
        b.last_login_ms
            .cmp(&a.last_login_ms)
            .then_with(|| a.username.cmp(&b.username))
    });
    deduped.truncate(MAX_REMEMBERED_ACCOUNTS);
    store.accounts = deduped;

    let normalized_last = store
        .last_username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty() && store.accounts.iter().any(|e| e.username == *u))
        .map(str::to_string)
        .or_else(|| store.accounts.first().map(|e| e.username.clone()));
    store.last_username = normalized_last;
    store
}

/// Fault-tolerant pure JSON parser; malformed payloads degrade cleanly to an empty store.
pub fn parse_store_json(raw: &str) -> RememberedAccountStore {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return RememberedAccountStore::default();
    }
    match serde_json::from_str::<RememberedAccountStore>(trimmed) {
        Ok(parsed) => normalize_store(parsed),
        Err(_) => RememberedAccountStore::default(),
    }
}

/// Deterministic JSON serializer for local persistence (zero password fields exist on the struct).
pub fn serialize_store_json(store: &RememberedAccountStore) -> String {
    serde_json::to_string(&normalize_store(store.clone())).unwrap_or_else(|_| "{}".to_string())
}

/// Pure toggle for the user's default "remember account" preference.
pub fn set_remember_enabled(
    store: &RememberedAccountStore,
    enabled: bool,
) -> RememberedAccountStore {
    let mut next = store.clone();
    next.remember_enabled = enabled;
    normalize_store(next)
}

/// Pure upsert saving or rotating a server-issued remember token for `username`.
pub fn upsert_remembered_account(
    store: &RememberedAccountStore,
    username: &str,
    remember_token: &str,
    expires_at_ms: i64,
    now_ms: i64,
) -> RememberedAccountStore {
    let uname = username.trim();
    let tok = remember_token.trim();
    if uname.is_empty() {
        return normalize_store(store.clone());
    }
    let mut next = store.clone();
    if let Some(existing) = next.accounts.iter_mut().find(|e| e.username == uname) {
        existing.remember_token = tok.to_string();
        existing.expires_at_ms = expires_at_ms;
        existing.last_login_ms = now_ms;
    } else {
        next.accounts.push(RememberedAccountEntry {
            username: uname.to_string(),
            remember_token: tok.to_string(),
            expires_at_ms,
            last_char_name: None,
            last_sect_zh: None,
            last_login_ms: now_ms,
        });
    }
    next.last_username = Some(uname.to_string());
    normalize_store(next)
}

/// Pure metadata refresh after receiving `ServerMsg::CharSnapshot` (updates char name & sect).
pub fn update_char_metadata(
    store: &RememberedAccountStore,
    username: &str,
    char_name: &str,
    sect_zh: Option<&str>,
    now_ms: i64,
) -> RememberedAccountStore {
    let uname = username.trim();
    let cname = char_name.trim();
    if uname.is_empty() || cname.is_empty() {
        return normalize_store(store.clone());
    }
    let mut next = store.clone();
    if let Some(existing) = next.accounts.iter_mut().find(|e| e.username == uname) {
        existing.last_char_name = Some(cname.to_string());
        existing.last_sect_zh = sect_zh.map(str::to_string);
        if now_ms > existing.last_login_ms {
            existing.last_login_ms = now_ms;
        }
        next.last_username = Some(uname.to_string());
    } else if next.remember_enabled {
        next.accounts.push(RememberedAccountEntry {
            username: uname.to_string(),
            remember_token: String::new(),
            expires_at_ms: 0,
            last_char_name: Some(cname.to_string()),
            last_sect_zh: sect_zh.map(str::to_string),
            last_login_ms: now_ms,
        });
        next.last_username = Some(uname.to_string());
    }
    normalize_store(next)
}

/// Pure recovery when the server rejects an expired/revoked token: drops secret, keeps username.
pub fn clear_token_keep_username(
    store: &RememberedAccountStore,
    username: &str,
) -> RememberedAccountStore {
    let uname = username.trim();
    let mut next = store.clone();
    if let Some(existing) = next.accounts.iter_mut().find(|e| e.username == uname) {
        existing.remember_token.clear();
        existing.expires_at_ms = 0;
    }
    normalize_store(next)
}

/// Pure removal when the user clicks "忘记此账号".
pub fn remove_remembered_account(
    store: &RememberedAccountStore,
    username: &str,
) -> RememberedAccountStore {
    let uname = username.trim();
    let mut next = store.clone();
    next.accounts.retain(|e| e.username != uname);
    if next.last_username.as_deref() == Some(uname) {
        next.last_username = None;
    }
    normalize_store(next)
}

/// Look up one remembered entry by exact trimmed username.
pub fn find_account<'a>(
    store: &'a RememberedAccountStore,
    username: &str,
) -> Option<&'a RememberedAccountEntry> {
    let uname = username.trim();
    store.accounts.iter().find(|e| e.username == uname)
}

/// Pick the preferred account to auto-fill on initial login screen load.
pub fn pick_preferred_account(store: &RememberedAccountStore) -> Option<&RememberedAccountEntry> {
    if let Some(ref last) = store.last_username {
        if let Some(found) = store.accounts.iter().find(|e| e.username == *last) {
            return Some(found);
        }
    }
    store.accounts.first()
}

/// Pick the next remembered account not currently active in `active_usernames` (for 5-open tabs).
/// Prefers accounts with a valid unexpired token before falling back to tokenless username slots.
pub fn pick_next_unused_account<'a>(
    store: &'a RememberedAccountStore,
    active_usernames: &[&str],
    now_ms: i64,
) -> Option<&'a RememberedAccountEntry> {
    let is_unused = |entry: &&RememberedAccountEntry| {
        !active_usernames
            .iter()
            .any(|active| active.trim() == entry.username)
    };
    store
        .accounts
        .iter()
        .find(|e| is_unused(e) && has_usable_token(e, now_ms))
        .or_else(|| store.accounts.iter().find(is_unused))
}

/// Load persisted remembered accounts from browser `localStorage` (WASM) or user config (Native).
pub fn load_remembered_accounts() -> RememberedAccountStore {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|s| s.get_item(REMEMBERED_ACCOUNTS_STORAGE_KEY).ok().flatten())
            .map(|raw| parse_store_json(&raw))
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        native_store_path()
            .map(|p| load_remembered_accounts_from_path(&p))
            .unwrap_or_default()
    }
}

/// Persist remembered accounts to browser `localStorage` (WASM) or user config (Native).
pub fn save_remembered_accounts(store: &RememberedAccountStore) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| "browser localStorage unavailable".to_string())?;
        let json = serialize_store_json(store);
        storage
            .set_item(REMEMBERED_ACCOUNTS_STORAGE_KEY, &json)
            .map_err(|e| format!("localStorage.setItem failed: {e:?}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = native_store_path()
            .ok_or_else(|| "unable to resolve client config directory".to_string())?;
        save_remembered_accounts_to_path(&path, store)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_store_path() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("XIANMENG_CLIENT_STATE_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed).join("remembered_accounts.json"));
        }
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| {
            std::path::PathBuf::from(h)
                .join(".config")
                .join("xianmeng")
                .join("remembered_accounts.json")
        })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_remembered_accounts_from_path(path: &std::path::Path) -> RememberedAccountStore {
    std::fs::read_to_string(path)
        .map(|raw| parse_store_json(&raw))
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_remembered_accounts_to_path(
    path: &std::path::Path,
    store: &RememberedAccountStore,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create config dir failed: {e}"))?;
    }
    let json = serialize_store_json(store);
    std::fs::write(path, json).map_err(|e| format!("write remembered accounts failed: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
