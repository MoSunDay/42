//! Pure-functional persistent remember-account token service (Turso Schema v14).
//!
//! Security invariants:
//! - Generates 256-bit OS CSPRNG tokens (`rem_<64 hex>`) and stores ONLY FIPS 180-4 SHA-256 hex
//!   digests in `account_remember_tokens` (zero plaintext passwords or raw tokens persisted).
//! - Supports 30-day sliding expiry, atomic single-use rotation (`rotate = true`), bounded active
//!   slot count per account (`MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT = 12`, safe for 5-boxing +
//!   multi-device), and uniform `GameErrorCode::InvalidToken` rejection without leaking accounts.

use rand::rngs::OsRng;
use rand::TryRngCore;
use shared_proto::{compute_sha256, format_schema_fingerprint, GameErrorCode};

use crate::db::{params, Database, DbError, OptionalExtension, TursoTx};

/// 30 days sliding remember-token lifetime in milliseconds.
pub const REMEMBER_TOKEN_TTL_MS: i64 = 30 * 86_400 * 1_000;

/// Maximum concurrent active remember tokens retained per account (oldest auto-revoked).
pub const MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT: usize = 12;

/// Maximum Unicode scalar length retained for optional client device labels.
pub const MAX_DEVICE_LABEL_CHARS: usize = 48;

const REMEMBER_TOKEN_PREFIX: &str = "rem_";
const INVALID_REMEMBER_TOKEN_MSG: &str = "记住登录凭据已失效或已过期，请重新输入密码登录";

/// Result of issuing a fresh remember-account token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedRememberToken {
    pub account_id: u64,
    pub username: String,
    pub remember_token: String,
    pub expires_at_ms: i64,
}

/// Result of authenticating via `ClientMsg::LoginWithRememberToken`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberAuthOutcome {
    pub account_id: u64,
    pub username: String,
    pub char_id: Option<u64>,
    pub rotated_token: Option<(String, i64)>,
}

/// Generate a cryptographically unpredictable 256-bit remember token (`rem_<64 lowercase hex>`).
pub fn generate_csprng_remember_token() -> String {
    let mut raw = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut raw)
        .expect("OS CSPRNG must be available for remember token generation");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(REMEMBER_TOKEN_PREFIX.len() + 64);
    out.push_str(REMEMBER_TOKEN_PREFIX);
    for &b in &raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Compute canonical lowercase SHA-256 hex digest of a raw remember token.
pub fn hash_remember_token(raw_token: &str) -> String {
    let digest = compute_sha256(raw_token.as_bytes());
    format_schema_fingerprint(&digest)
}

/// Pure sanitizer stripping control characters and bounding `device_label` length.
pub fn sanitize_device_label(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_DEVICE_LABEL_CHARS)
        .collect()
}

fn is_valid_token_syntax(token: &str) -> bool {
    let Some(hex_part) = token.strip_prefix(REMEMBER_TOKEN_PREFIX) else {
        return false;
    };
    hex_part.len() == 64 && hex_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn prune_excess_active_tokens(tx: &TursoTx<'_>, account_id: i64) -> Result<(), DbError> {
    let mut stmt = tx.prepare(
        "SELECT token_id
         FROM account_remember_tokens
         WHERE account_id = ?1 AND revoked = 0
         ORDER BY last_used_at_ms DESC, token_id DESC",
    )?;
    let mut rows = stmt.query([account_id])?;
    let mut active_ids: Vec<i64> = Vec::new();
    while let Some(row) = rows.next()? {
        active_ids.push(row.get(0)?);
    }
    drop(rows);
    drop(stmt);

    for &stale_id in active_ids
        .iter()
        .skip(MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT)
    {
        tx.execute(
            "UPDATE account_remember_tokens SET revoked = 1 WHERE token_id = ?1",
            [stale_id],
        )?;
    }
    Ok(())
}

/// Issue and persist a new hashed remember-account token for an already-authenticated `account_id`.
pub fn issue_remember_token(
    db: &Database,
    account_id: u64,
    device_label: &str,
    now_ms: i64,
) -> Result<IssuedRememberToken, DbError> {
    let label = sanitize_device_label(device_label);
    let expires_at_ms = now_ms.saturating_add(REMEMBER_TOKEN_TTL_MS);

    db.with_immediate_tx(|tx| {
        let username: Option<String> = tx
            .query_row(
                "SELECT username FROM accounts WHERE account_id = ?1",
                [account_id as i64],
                |r| r.get(0),
            )
            .optional()?;
        let Some(username) = username else {
            return Err(DbError::rejected(
                GameErrorCode::AuthFailed,
                "账号不存在，无法签发记住凭据",
            ));
        };

        let raw_token = generate_csprng_remember_token();
        let token_hash = hash_remember_token(&raw_token);
        tx.execute(
            "INSERT INTO account_remember_tokens
                (account_id, token_hash, device_label, expires_at_ms, last_used_at_ms, revoked, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                account_id as i64,
                token_hash.as_str(),
                label.as_str(),
                expires_at_ms,
                now_ms,
                now_ms,
            ],
        )?;
        prune_excess_active_tokens(tx, account_id as i64)?;

        Ok(IssuedRememberToken {
            account_id,
            username,
            remember_token: raw_token,
            expires_at_ms,
        })
    })
}

/// Verify `(username, raw_token)` against `account_remember_tokens`, optionally rotating atomically.
pub fn authenticate_with_remember_token(
    db: &Database,
    username: &str,
    raw_token: &str,
    rotate: bool,
    now_ms: i64,
) -> Result<RememberAuthOutcome, DbError> {
    let uname = username.trim();
    let tok = raw_token.trim();
    if uname.is_empty() || !is_valid_token_syntax(tok) {
        return Err(DbError::rejected(
            GameErrorCode::InvalidToken,
            INVALID_REMEMBER_TOKEN_MSG,
        ));
    }

    let token_hash = hash_remember_token(tok);
    let next_expires_at_ms = now_ms.saturating_add(REMEMBER_TOKEN_TTL_MS);

    db.with_immediate_tx(|tx| {
        let row: Option<(i64, i64, String, String, i64, i64)> = tx
            .query_row(
                "SELECT t.token_id, t.account_id, a.username, t.device_label, t.expires_at_ms, t.revoked
                 FROM account_remember_tokens t
                 INNER JOIN accounts a ON a.account_id = t.account_id
                 WHERE t.token_hash = ?1",
                [token_hash.as_str()],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;

        let Some((token_id, account_id, db_username, device_label, expires_at_ms, revoked)) = row
        else {
            return Err(DbError::rejected(
                GameErrorCode::InvalidToken,
                INVALID_REMEMBER_TOKEN_MSG,
            ));
        };

        if db_username != uname || revoked != 0 || expires_at_ms <= now_ms {
            return Err(DbError::rejected(
                GameErrorCode::InvalidToken,
                INVALID_REMEMBER_TOKEN_MSG,
            ));
        }

        let rotated_token = if rotate {
            tx.execute(
                "UPDATE account_remember_tokens
                 SET revoked = 1, last_used_at_ms = ?1
                 WHERE token_id = ?2",
                params![now_ms, token_id],
            )?;
            let fresh_token = generate_csprng_remember_token();
            let fresh_hash = hash_remember_token(&fresh_token);
            tx.execute(
                "INSERT INTO account_remember_tokens
                    (account_id, token_hash, device_label, expires_at_ms, last_used_at_ms, revoked, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![
                    account_id,
                    fresh_hash.as_str(),
                    device_label.as_str(),
                    next_expires_at_ms,
                    now_ms,
                    now_ms,
                ],
            )?;
            prune_excess_active_tokens(tx, account_id)?;
            Some((fresh_token, next_expires_at_ms))
        } else {
            tx.execute(
                "UPDATE account_remember_tokens
                 SET last_used_at_ms = ?1, expires_at_ms = ?2
                 WHERE token_id = ?3",
                params![now_ms, next_expires_at_ms, token_id],
            )?;
            None
        };

        let char_id: Option<i64> = tx
            .query_row(
                "SELECT char_id FROM characters WHERE account_id = ?1",
                [account_id],
                |r| r.get(0),
            )
            .optional()?;

        Ok(RememberAuthOutcome {
            account_id: account_id as u64,
            username: db_username,
            char_id: char_id.map(|id| id as u64),
            rotated_token,
        })
    })
}

/// Revoke a specific remember-account token by its raw secret (safe both before and after login).
pub fn revoke_remember_token(
    db: &Database,
    raw_token: &str,
    now_ms: i64,
) -> Result<bool, DbError> {
    let tok = raw_token.trim();
    if !is_valid_token_syntax(tok) {
        return Ok(false);
    }
    let token_hash = hash_remember_token(tok);
    db.with_immediate_tx(|tx| {
        let changed = tx.execute(
            "UPDATE account_remember_tokens
             SET revoked = 1, last_used_at_ms = ?1
             WHERE token_hash = ?2 AND revoked = 0",
            params![now_ms, token_hash.as_str()],
        )?;
        Ok(changed > 0)
    })
}

/// Count currently active (unrevoked & unexpired) remember tokens for `account_id`.
pub fn active_remember_token_count(
    db: &Database,
    account_id: u64,
    now_ms: i64,
) -> Result<usize, DbError> {
    db.with_conn(|conn| {
        let count: i64 = conn.query_row(
            "SELECT COUNT(1)
             FROM account_remember_tokens
             WHERE account_id = ?1 AND revoked = 0 AND expires_at_ms > ?2",
            params![account_id as i64, now_ms],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_token_generation_and_hashing_format() {
        let t1 = generate_csprng_remember_token();
        let t2 = generate_csprng_remember_token();
        assert_ne!(t1, t2);
        assert!(is_valid_token_syntax(&t1));
        assert!(!is_valid_token_syntax("tok_short"));
        assert!(!is_valid_token_syntax("rem_ZZZZ"));
        let h1 = hash_remember_token(&t1);
        assert_eq!(h1.len(), 64);
        assert_ne!(h1, t1);
    }

    #[test]
    fn device_label_sanitizer_strips_controls_and_caps_len() {
        let dirty = "  WebTab#1\n\r\t";
        assert_eq!(sanitize_device_label(dirty), "WebTab#1");
        let long = "仙".repeat(80);
        assert_eq!(
            sanitize_device_label(&long).chars().count(),
            MAX_DEVICE_LABEL_CHARS
        );
    }
}
