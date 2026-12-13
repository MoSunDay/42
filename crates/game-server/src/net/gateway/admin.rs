//! Operations HTTP Admin API (`POST /admin/war/*`, `POST /admin/backup`).

use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::war_settlement::settle_war_epoch_atomic;

use super::admin_anticheat::handle_admin_anticheat_post;
use super::GatewayState;


pub(super) async fn handle_admin_post(path: &str, state: &Arc<GatewayState>) -> (&'static str, String) {
    if let Some(resp) = handle_admin_anticheat_post(path, state).await {
        return resp;
    }
    match path {
        "/admin/war/register" => {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            match state
                .guild_war
                .open_registration(&state.db, &state.guilds, epoch)
            {
                Ok(()) => (
                    "200 OK",
                    serde_json::json!({
                        "ok": true,
                        "war_epoch": epoch,
                        "stage": format!("{:?}", state.guild_war.stage()),
                    })
                    .to_string(),
                ),
                Err(e) => (
                    "400 Bad Request",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/prepare" => {
            match state
                .guild_war
                .begin_preparation(&state.db, &state.sessions)
            {
                Ok(notified) => (
                    "200 OK",
                    serde_json::json!({
                        "ok": true,
                        "stage": format!("{:?}", state.guild_war.stage()),
                        "notified_sessions": notified,
                    })
                    .to_string(),
                ),
                Err(e) => (
                    "400 Bad Request",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/battle" => match state.guild_war.begin_battle(&state.db) {
            Ok(()) => (
                "200 OK",
                serde_json::json!({
                    "ok": true,
                    "stage": format!("{:?}", state.guild_war.stage()),
                })
                .to_string(),
            ),
            Err(e) => (
                "400 Bad Request",
                serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
            ),
        },
        "/admin/war/settle" => {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            let winners = match state.guild_war.lock_and_enter_settling(&state.db) {
                Ok(w) => w,
                Err(e) => {
                    return (
                        "400 Bad Request",
                        serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                    );
                }
            };
            let seed = crate::db::now_unix_ms() as u64 ^ ((epoch as u64) << 16);
            match settle_war_epoch_atomic(
                &state.db,
                &state.data,
                &state.world,
                &state.guilds,
                &state.guild_war,
                &state.war_auctions,
                &state.sessions,
                epoch,
                &winners,
                100,
                seed,
            ) {
                Ok(rep) => {
                    state.current_war_epoch.fetch_add(1, Ordering::Relaxed);
                    (
                        "200 OK",
                        serde_json::json!({
                            "ok": true,
                            "war_epoch": epoch,
                            "next_war_epoch": state.current_war_epoch.load(Ordering::Relaxed),
                            "destroyed_count": rep.destroyed_count,
                            "extended_count": rep.extended_count,
                            "spawned_auction_lots": rep.spawned_auction_lots.len(),
                        })
                        .to_string(),
                    )
                }
                Err(e) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/idle" => {
            state.guild_war.finish_epoch_to_idle(&state.guilds);
            (
                "200 OK",
                serde_json::json!({
                    "ok": true,
                    "stage": format!("{:?}", state.guild_war.stage()),
                })
                .to_string(),
            )
        }
        "/admin/backup" => {
            let ts = crate::db::now_unix_ms();
            let dest = state.backup_dir.join(format!("xianmeng_backup_{ts}.sqlite"));
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || st.db.hot_backup_to(&dest)).await;
            match res {
                Ok(Ok(path)) => {
                    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    (
                        "200 OK",
                        serde_json::json!({
                            "ok": true,
                            "backup_path": path.display().to_string(),
                            "bytes": bytes,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
                Err(e) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        _ => (
            "404 Not Found",
            serde_json::json!({ "ok": false, "error": format!("unknown admin endpoint '{path}'") })
                .to_string(),
        ),
    }
}
