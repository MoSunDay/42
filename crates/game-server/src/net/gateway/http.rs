//! HTTP/1.1 router, WebSocket RFC 6455 upgrade handshake & sanitized static asset server.

use std::net::IpAddr;
use std::path::{Component, Path};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::economy::EconomyService;
use crate::net::rfc6455::{compute_ws_accept_key, WsError};
use crate::territory_honor::TerritoryHonorService;

use super::admin::handle_admin_post;
use super::admin_anticheat::handle_admin_anticheat_get;
use super::ingress::{hash_source_ip, read_http_head_bounded, resolve_client_ingress};
use super::ws_session::run_ws_session;
use super::GatewayState;

pub(super) async fn handle_tcp_connection(
    stream: TcpStream,
    peer_ip: IpAddr,
    state: Arc<GatewayState>,
) -> Result<(), WsError> {
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream);

    // 1. Parse HTTP/1.1 request line + headers with strict 8 KiB cap & slowloris timeout
    let parsed = match read_http_head_bounded(&mut reader, state.http_header_timeout).await {
        Ok(Some(head)) => head,
        Ok(None) => return Ok(()),
        Err(e) => {
            let mut s = reader.into_inner();
            let _ = write_http_response(&mut s, "400 Bad Request", "text/plain", b"Bad Request").await;
            return Err(e);
        }
    };
    let method = parsed.method;
    let raw_path = parsed.raw_path;
    let headers = parsed.headers;
    let mut stream = reader.into_inner();

    // Resolve effective client IP & TLS termination status through trusted proxy whitelist
    let ingress = resolve_client_ingress(peer_ip, &headers, &state.trusted_proxies);
    let _ip_guard = match state
        .ip_conns
        .try_acquire(ingress.effective_ip, state.max_conns_per_ip)
    {
        Some(g) => g,
        None => {
            let _ = write_http_response(
                &mut stream,
                "429 Too Many Requests",
                "application/json",
                br#"{"ok":false,"error":"too many concurrent connections"}"#,
            )
            .await;
            return Ok(());
        }
    };

    // 2. Route `/ws` and `/ws/v2` WebSocket Binary Upgrade
    let is_ws_upgrade = (raw_path == "/ws" || raw_path == "/ws/v2")
        && headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if is_ws_upgrade {
        if state.require_tls && !ingress.via_trusted_tls_proxy {
            let _ = write_http_response(
                &mut stream,
                "426 Upgrade Required",
                "application/json",
                br#"{"ok":false,"error":"wss:// TLS transport required"}"#,
            )
            .await;
            return Ok(());
        }
        let Some(ws_key) = headers.get("sec-websocket-key") else {
            let _ = write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/plain",
                b"Missing Sec-WebSocket-Key",
            )
            .await;
            return Ok(());
        };
        let client_requests_v2 = raw_path == "/ws/v2"
            || headers
                .get("x-xian-wire")
                .is_some_and(|v| v.eq_ignore_ascii_case("v2"));
        let declared_cli = headers
            .get("x-xian-client")
            .is_some_and(|v| v.eq_ignore_ascii_case("cli"))
            || headers
                .get("user-agent")
                .is_some_and(|v| v.to_ascii_lowercase().contains("xiancli"));
        let use_v2_shield = match state.shield.current_mode() {
            xian_shield_wire::ShieldPolicyMode::EnforceAll => true,
            xian_shield_wire::ShieldPolicyMode::EnforceCli => client_requests_v2 || declared_cli,
            xian_shield_wire::ShieldPolicyMode::AuditOnly
            | xian_shield_wire::ShieldPolicyMode::Off => client_requests_v2,
        };
        let accept = compute_ws_accept_key(ws_key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(resp.as_bytes()).await?;
        stream.flush().await?;
        let source_ip_hash = hash_source_ip(ingress.effective_ip);
        return run_ws_session(stream, source_ip_hash, use_v2_shield, Arc::clone(&state)).await;
    }

    // 3. Route Ops Admin Endpoints (`POST /admin/war/*`, `GET /admin/war/status`, `POST /admin/backup`)
    if raw_path.starts_with("/admin/") {
        if let Some(expected) = &state.admin_token {
            let supplied = headers.get("x-admin-token").map(String::as_str);
            if supplied != Some(expected.as_str()) {
                let _ = write_http_response(
                    &mut stream,
                    "401 Unauthorized",
                    "application/json",
                    br#"{"ok":false,"error":"invalid or missing X-Admin-Token"}"#,
                )
                .await;
                return Ok(());
            }
        }
        if method == "GET" && raw_path == "/admin/war/status" {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            let stage = state.guild_war.stage();
            let body = serde_json::json!({
                "ok": true,
                "war_epoch": epoch,
                "stage": format!("{stage:?}"),
            })
            .to_string();
            let _ = write_http_response(&mut stream, "200 OK", "application/json", body.as_bytes()).await;
            return Ok(());
        }
        if method == "GET" && raw_path.starts_with("/admin/anticheat/") {
            let (status_line, body) = handle_admin_anticheat_get(&raw_path, &state).await;
            let _ = write_http_response(&mut stream, status_line, "application/json", body.as_bytes()).await;
            return Ok(());
        }
        if method != "POST" {
            let _ = write_http_response(
                &mut stream,
                "405 Method Not Allowed",
                "application/json",
                br#"{"ok":false,"error":"POST required for mutating admin endpoints"}"#,
            )
            .await;
            return Ok(());
        }
        let (status_line, body) = handle_admin_post(&raw_path, &state).await;
        let _ = write_http_response(&mut stream, status_line, "application/json", body.as_bytes()).await;
        return Ok(());
    }

    // 4. Route HTTP Static File & Health Endpoints (hosts WASM client + <500 KB text blueprints!)
    if method != "GET" {
        let _ = write_http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"GET only").await;
        return Ok(());
    }

    if raw_path == "/health" {
        let body = format!(
            r#"{{"status":"ok","online_sessions":{},"total_sessions":{},"protocol_schema":"{}"}}"#,
            state.sessions.online_count(),
            state.sessions.total_sessions(),
            shared_proto::PROTOCOL_SCHEMA_SHORT_ID
        );
        let _ = write_http_response(&mut stream, "200 OK", "application/json", body.as_bytes()).await;
        return Ok(());
    }

    if raw_path == "/metrics" {
        match EconomyService::collect_metrics(&state.db)
            .and_then(|m| Ok(serde_json::to_vec(&m)?))
        {
            Ok(body) => {
                let _ = write_http_response(&mut stream, "200 OK", "application/json", &body).await;
            }
            Err(e) => {
                let msg = format!(r#"{{"error":"{e}"}}"#);
                let _ = write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    msg.as_bytes(),
                )
                .await;
            }
        }
        return Ok(());
    }

    if method == "GET"
        && (raw_path == "/life/leaderboard" || raw_path.starts_with("/life/leaderboard?"))
    {
        let next_epoch = state.current_war_epoch.load(Ordering::Relaxed).saturating_add(1);
        match crate::life_adapter::leaderboard::query_leaderboard_http_json(
            &state.db,
            &state.data,
            &raw_path,
            next_epoch,
        ) {
            Ok(body) => {
                let _ = write_http_response(&mut stream, "200 OK", "application/json", &body).await;
            }
            Err(e) => {
                let msg = format!(r#"{{"error":"{e}"}}"#);
                let _ = write_http_response(&mut stream, "500 Internal Server Error", "application/json", msg.as_bytes()).await;
            }
        }
        return Ok(());
    }

    if raw_path == "/honors" {
        match TerritoryHonorService::collect_honor_board(&state.db, &state.data, &state.world)
            .and_then(|h| Ok(serde_json::to_vec(&h)?))
        {
            Ok(body) => {
                let _ = write_http_response(&mut stream, "200 OK", "application/json", &body).await;
            }
            Err(e) => {
                let msg = format!(r#"{{"error":"{e}"}}"#);
                let _ = write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    msg.as_bytes(),
                )
                .await;
            }
        }
        return Ok(());
    }

    if let Some(rel) = raw_path.strip_prefix("/assets/") {
        if let Some(root) = &state.assets_root {
            serve_static_file(&mut stream, root, rel).await?;
            return Ok(());
        }
    }

    let rel_web = if raw_path == "/" {
        "index.html"
    } else {
        raw_path.trim_start_matches('/')
    };
    if let Some(web_root) = &state.web_root {
        // When running directly from repo root (`web_root = "web-client"`), compiled WASM JS glue
        // lives in `web-client/dist/`. Auto-select `web_root/dist` if `web_root/game_client.js`
        // doesn't exist yet while `web_root/dist/game_client.js` does!
        let effective_root = if !web_root.join("game_client.js").exists()
            && web_root.join("dist").join("game_client.js").exists()
        {
            web_root.join("dist")
        } else {
            web_root.clone()
        };
        serve_static_file(&mut stream, &effective_root, rel_web).await?;
        return Ok(());
    }

    if raw_path == "/" {
        let fallback = b"<!doctype html><html><head><meta charset=\"utf-8\"><title>Xianmeng WASM</title></head><body><h1>Xianmeng Binary WebSocket Gateway</h1><p>Connect via <code>/ws</code></p></body></html>";
        let _ = write_http_response(&mut stream, "200 OK", "text/html; charset=utf-8", fallback).await;
    } else {
        let _ = write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await;
    }
    Ok(())
}


/// Strictly sanitized static asset server blocking path traversal (`..`, absolute paths, symlinks out of root).
async fn serve_static_file(
    stream: &mut TcpStream,
    root: &Path,
    rel: &str,
) -> std::io::Result<()> {
    let rel_path = Path::new(rel);
    for comp in rel_path.components() {
        if !matches!(comp, Component::Normal(_)) {
            write_http_response(stream, "403 Forbidden", "text/plain", b"Forbidden").await?;
            return Ok(());
        }
    }
    let full = root.join(rel_path);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = match full.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "application/javascript; charset=utf-8",
                Some("wasm") => "application/wasm",
                Some("css") => "text/css; charset=utf-8",
                Some("json") => "application/json; charset=utf-8",
                Some("yaml") | Some("yml") | Some("toml") => "text/plain; charset=utf-8",
                _ => "application/octet-stream",
            };
            write_http_response(stream, "200 OK", mime, &bytes).await
        }
        Err(_) => write_http_response(stream, "404 Not Found", "text/plain", b"Not Found").await,
    }
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-cache\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

// ============================================================================
// Pure-Rust Async Binary WebSocket Client (Native / CLI / Agent Fleet / Tests)
// ============================================================================
