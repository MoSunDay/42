//! Lightweight Zero-Dependency Pure-Rust HTTP/1.1 API Server (`http_server.rs`) for
//! XianArena's "Current Optimal Solution" Tactical Oracle & Chinese Replay Coach.
//!
//! Endpoints:
//! - `GET  /health`                   — Readiness probe & loaded model metadata
//! - `GET  /`                         — Chinese API console overview page
//! - `POST /api/oracle/analyze-turn`  — Single-turn `BattleSnapshot` -> Top-3 optimal solutions JSON
//! - `POST /api/oracle/analyze-replay` — Full `BattleReplay` -> ReplayCoachReport JSON
//! - `POST /api/oracle/analyze-replay-html` — Full `BattleReplay` -> Self-contained offline HTML

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use game_core::battle::BattleReplay;
use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::BattleSide;

use crate::oracle::analyzer::{OraclePerspective, OracleTurnRequest, TacticalOracle};
use crate::oracle::coach::ReplayCoachConfig;
use crate::search::NeuralGuidanceContext;

const MAX_HTTP_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Request payload accepted by `POST /api/oracle/analyze-replay` and `/analyze-replay-html`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OracleReplayRequest {
    pub replay: BattleReplay,
    #[serde(default = "default_side")]
    pub side: BattleSide,
    #[serde(default = "default_perspective")]
    pub perspective: OraclePerspective,
    #[serde(default = "default_replay_sims")]
    pub simulations_per_turn: u32,
    #[serde(default = "default_blunder_pct")]
    pub blunder_threshold_pct: f32,
    #[serde(default = "default_replay_seed")]
    pub seed: u64,
}

fn default_side() -> BattleSide {
    BattleSide::TeamA
}

fn default_perspective() -> OraclePerspective {
    OraclePerspective::Omniscient
}

fn default_replay_sims() -> u32 {
    48
}

fn default_blunder_pct() -> f32 {
    8.0
}

fn default_replay_seed() -> u64 {
    2026_2602
}

/// Configuration for `OracleHttpServer`.
#[derive(Debug, Clone)]
pub struct OracleHttpConfig {
    pub bind_addr: String,
    pub model_label: String,
}

impl Default for OracleHttpConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:8095".into(),
            model_label: "psro_champion_v1".into(),
        }
    }
}

/// Handle to a running background `OracleHttpServer` (supports clean graceful shutdown in tests/daemons).
pub struct OracleHttpHandle {
    pub local_addr: SocketAddr,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl OracleHttpHandle {
    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.local_addr);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for OracleHttpHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.local_addr);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Pure-Rust HTTP/1.1 Tactical Oracle API server.
pub struct OracleHttpServer;

impl OracleHttpServer {
    /// Start listening on `cfg.bind_addr` in a background thread and return `OracleHttpHandle`.
    pub fn spawn(
        data: Arc<GameData>,
        guidance: Arc<NeuralGuidanceContext>,
        cfg: OracleHttpConfig,
    ) -> Result<OracleHttpHandle, String> {
        let listener = TcpListener::bind(&cfg.bind_addr)
            .map_err(|e| format!("bind {} failed: {e}", cfg.bind_addr))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("set_nonblocking failed: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let model_label = cfg.model_label;

        let join = thread::spawn(move || {
            while !stop_bg.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        if stop_bg.load(Ordering::SeqCst) {
                            break;
                        }
                        let d = Arc::clone(&data);
                        let g = Arc::clone(&guidance);
                        let lbl = model_label.clone();
                        thread::spawn(move || {
                            let _ = handle_connection(stream, &d, &g, &lbl);
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(8));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(OracleHttpHandle {
            local_addr,
            stop,
            join: Some(join),
        })
    }

    /// Blocking foreground serve loop for CLI `xianarena oracle-serve`.
    pub fn serve_blocking(
        data: Arc<GameData>,
        guidance: Arc<NeuralGuidanceContext>,
        cfg: OracleHttpConfig,
    ) -> Result<(), String> {
        let listener = TcpListener::bind(&cfg.bind_addr)
            .map_err(|e| format!("bind {} failed: {e}", cfg.bind_addr))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        eprintln!(
            "XianArena Tactical Oracle HTTP API listening on http://{local_addr} (model={})",
            cfg.model_label
        );
        for stream in listener.incoming().flatten() {
            let d = Arc::clone(&data);
            let g = Arc::clone(&guidance);
            let lbl = cfg.model_label.clone();
            thread::spawn(move || {
                let _ = handle_connection(stream, &d, &g, &lbl);
            });
        }
        Ok(())
    }
}

fn handle_connection(
    mut stream: TcpStream,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    model_label: &str,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return write_response(&mut stream, 400, "application/json", r#"{"error":"bad request"}"#);
    }
    let method = parts[0];
    let path = parts[1].split('?').next().unwrap_or(parts[1]);

    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    if content_length > MAX_HTTP_BODY_BYTES {
        return write_response(
            &mut stream,
            413,
            "application/json",
            r#"{"error":"payload exceeds 8 MiB limit"}"#,
        );
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    if method == "OPTIONS" {
        return write_response(&mut stream, 204, "text/plain", "");
    }

    match (method, path) {
        ("GET", "/health") => {
            let payload = serde_json::json!({
                "status": "ok",
                "service": "xianarena-tactical-oracle",
                "model": model_label,
                "catalog_size": guidance.catalog.len(),
                "d_model": guidance.runtime.config.d_model,
            });
            write_response(&mut stream, 200, "application/json; charset=utf-8", &payload.to_string())
        }
        ("GET", "/") => {
            let html = format!(
                "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/><title>仙盟斩道 Tactical Oracle API</title></head>\
                 <body style=\"background:#0f172a;color:#e2e8f0;font-family:sans-serif;padding:24px\">\
                 <h1>仙盟斩道 · 当下最优解战术分析器 (Oracle HTTP API)</h1>\
                 <p>当前模型：<code>{model_label}</code> | 技能语义库：<code>{}</code> 维机制向量</p>\
                 <ul>\
                   <li><code>GET /health</code> — 服务健康检查</li>\
                   <li><code>POST /api/oracle/analyze-turn</code> — 输入 <code>BattleSnapshot</code>，输出胜率 V(s)、Top-3 10单位人宠最优解与中文归因 JSON</li>\
                   <li><code>POST /api/oracle/analyze-replay</code> — 输入 <code>BattleReplay</code>，输出整场胜率曲线、Blunder 清单与 Top-3 替代解 JSON</li>\
                   <li><code>POST /api/oracle/analyze-replay-html</code> — 输入 <code>BattleReplay</code>，直接返回独立离线 HTML 复盘报告</li>\
                 </ul></body></html>",
                guidance.catalog.len()
            );
            write_response(&mut stream, 200, "text/html; charset=utf-8", &html)
        }
        ("POST", "/api/oracle/analyze-turn") => {
            let req: OracleTurnRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(e) => {
                    let msg = serde_json::json!({"error": format!("invalid JSON: {e}")}).to_string();
                    return write_response(&mut stream, 400, "application/json; charset=utf-8", &msg);
                }
            };
            match TacticalOracle::analyze_snapshot(
                &req.snapshot,
                data,
                guidance,
                req.side,
                req.perspective,
                req.simulations,
                req.seed,
            ) {
                Ok(rep) => {
                    let s = serde_json::to_string(&rep).unwrap_or_else(|_| "{}".into());
                    write_response(&mut stream, 200, "application/json; charset=utf-8", &s)
                }
                Err(e) => {
                    let msg = serde_json::json!({"error": e}).to_string();
                    write_response(&mut stream, 422, "application/json; charset=utf-8", &msg)
                }
            }
        }
        ("POST", "/api/oracle/analyze-replay") | ("POST", "/api/oracle/analyze-replay-html") => {
            let req: OracleReplayRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(e) => {
                    let msg = serde_json::json!({"error": format!("invalid JSON: {e}")}).to_string();
                    return write_response(&mut stream, 400, "application/json; charset=utf-8", &msg);
                }
            };
            let cfg = ReplayCoachConfig {
                focus_side: req.side,
                perspective: req.perspective,
                simulations_per_turn: req.simulations_per_turn.max(16),
                blunder_threshold_pct: req.blunder_threshold_pct,
                seed: req.seed,
            };
            match TacticalOracle::analyze_replay(&req.replay, data, guidance, &cfg) {
                Ok(rep) => {
                    if path.ends_with("-html") {
                        write_response(&mut stream, 200, "text/html; charset=utf-8", &rep.render_html())
                    } else {
                        let s = serde_json::to_string(&rep).unwrap_or_else(|_| "{}".into());
                        write_response(&mut stream, 200, "application/json; charset=utf-8", &s)
                    }
                }
                Err(e) => {
                    let msg = serde_json::json!({"error": e}).to_string();
                    write_response(&mut stream, 422, "application/json; charset=utf-8", &msg)
                }
            }
        }
        _ => write_response(
            &mut stream,
            404,
            "application/json; charset=utf-8",
            r#"{"error":"route not found"}"#,
        ),
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &str,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        _ => "Internal Server Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}
