//! Protected Ops HTTP Admin endpoints for anti-cheat metrics, audit events, sanctions & mode rollout.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::config::parse_shield_mode;

use super::audit_sink::{lift_sanction, query_persisted_audit_events, query_sanctions};
use super::GatewayState;

pub(super) async fn handle_admin_anticheat_get(
    path: &str,
    state: &Arc<GatewayState>,
) -> (&'static str, String) {
    match path {
        "/admin/anticheat/metrics" => {
            let buffered = state.anticheat.recent_audit_events(500);
            let mut rule_hits: BTreeMap<String, u64> = BTreeMap::new();
            for rec in &buffered {
                *rule_hits.entry(format!("{:?}", rec.rule)).or_insert(0) += 1;
            }
            let st_db = Arc::clone(state);
            let since_24h = super::shield::now_unix_ms().saturating_sub(86_400_000) as i64;
            let bing_plus_captures_24h: i64 = tokio::task::spawn_blocking(move || {
                st_db
                    .db
                    .with_conn(|c| {
                        let cnt: i64 = c
                            .query_row(
                                "SELECT COUNT(*) FROM pet_realm_capture_logs
                                 WHERE grade IN ('bing', 'yi', 'jia') AND created_at >= ?1",
                                crate::db::params![since_24h],
                                |row| row.get(0),
                            )
                            .unwrap_or(0);
                        Ok(cnt)
                    })
                    .unwrap_or(0)
            })
            .await
            .unwrap_or(0);
            let body = serde_json::json!({
                "ok": true,
                "mode": format!("{:?}", state.shield.current_mode()),
                "pet_realm_bing_plus_captures_24h": bing_plus_captures_24h,
                "protocol_schema": shared_proto::PROTOCOL_SCHEMA_SHORT_ID,
                "online_sessions": state.sessions.online_count(),
                "v1_connections": state.shield.v1_connections.load(Ordering::Relaxed),
                "v2_handshakes_ok": state.shield.v2_handshakes_ok.load(Ordering::Relaxed),
                "v2_handshakes_rejected": state.shield.v2_handshakes_rejected.load(Ordering::Relaxed),
                "v2_mac_rejects": state.shield.v2_mac_rejects.load(Ordering::Relaxed),
                "v2_replay_rejects": state.shield.v2_replay_rejects.load(Ordering::Relaxed),
                "keepalive_kicks": state.shield.keepalive_kicks.load(Ordering::Relaxed),
                "idempotency_active": state.idempotency.active_count(),
                "audit_events_buffered": state.anticheat.total_audit_events(),
                "audit_events_persisted": state.anticheat.persisted_audit_count(),
                "rule_hit_counts": rule_hits,
            })
            .to_string();
            ("200 OK", body)
        }
        "/admin/anticheat/events" => {
            let st = Arc::clone(state);
            let persisted = tokio::task::spawn_blocking(move || query_persisted_audit_events(&st.db, 100))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            let buffered = state.anticheat.recent_audit_events(100);
            let body = serde_json::json!({
                "ok": true,
                "persisted_count": persisted.len(),
                "buffered_count": buffered.len(),
                "persisted": persisted,
                "recent_buffered": buffered,
            })
            .to_string();
            ("200 OK", body)
        }
        "/admin/anticheat/sanctions" => {
            let st = Arc::clone(state);
            let sanctions = tokio::task::spawn_blocking(move || query_sanctions(&st.db, 100))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            let body = serde_json::json!({
                "ok": true,
                "count": sanctions.len(),
                "sanctions": sanctions,
            })
            .to_string();
            ("200 OK", body)
        }
        _ => (
            "404 Not Found",
            serde_json::json!({ "ok": false, "error": format!("unknown anticheat GET endpoint '{path}'") })
                .to_string(),
        ),
    }
}

pub(super) async fn handle_admin_anticheat_post(
    path: &str,
    state: &Arc<GatewayState>,
) -> Option<(&'static str, String)> {
    if let Some(raw_mode) = path.strip_prefix("/admin/anticheat/mode/") {
        let mode = parse_shield_mode(raw_mode);
        state.shield.set_mode(mode);
        return Some((
            "200 OK",
            serde_json::json!({
                "ok": true,
                "mode": format!("{mode:?}"),
            })
            .to_string(),
        ));
    }
    if let Some(raw_acct) = path.strip_prefix("/admin/anticheat/unban/") {
        let Ok(acct_id) = raw_acct.parse::<u64>() else {
            return Some((
                "400 Bad Request",
                serde_json::json!({ "ok": false, "error": "invalid account_id" }).to_string(),
            ));
        };
        let st = Arc::clone(state);
        let now = crate::db::now_unix_ms();
        let res = tokio::task::spawn_blocking(move || lift_sanction(&st.db, acct_id, now, "admin_lifted"))
            .await
            .ok()
            .and_then(|r| r.ok());
        return match res {
            Some(updated) => Some((
                "200 OK",
                serde_json::json!({
                    "ok": true,
                    "account_id": acct_id,
                    "updated_rows": updated,
                })
                .to_string(),
            )),
            None => Some((
                "500 Internal Server Error",
                serde_json::json!({ "ok": false, "error": "failed to update sanction" }).to_string(),
            )),
        };
    }
    None
}
