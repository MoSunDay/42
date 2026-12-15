//! Pure Rust Multi-Threaded HTTP/1.1 Web Console Management Platform Server (zero external HTTP deps).

mod api_assets;
mod api_assets_edit;
mod api_audio;
mod api_items;
mod api_maps;
mod api_ops;
mod api_paperdoll;
pub mod hot_reload;
mod http;
mod router;
#[cfg(test)]
mod studio_tooling_tests;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::core::data::Value;
use crate::cui::CuiContext;

#[allow(unused_imports)]
pub(crate) use http::expand_html_includes;
#[allow(unused_imports)]
pub use http::{parse_byte_range, HttpRequest};
pub use router::route_request;

use http::{read_http_request, write_http_response_full};

#[derive(Debug, Clone)]
pub struct JobRecord {
    pub job_id: String,
    pub kind: String,
    pub target: String,
    pub status: String, // "running" | "done" | "failed"
    pub started_unix: u64,
    pub duration_ms: u64,
    pub completed: usize,
    pub total: usize,
    pub current_asset: String,
    pub summary: String,
    pub error: Option<String>,
}

impl JobRecord {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("job_id", Value::Str(self.job_id.clone()));
        m.insert("kind", Value::Str(self.kind.clone()));
        m.insert("target", Value::Str(self.target.clone()));
        m.insert("status", Value::Str(self.status.clone()));
        m.insert("started_unix", Value::Int(self.started_unix as i64));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m.insert("completed", Value::Int(self.completed as i64));
        m.insert("total", Value::Int(self.total as i64));
        m.insert("current_asset", Value::Str(self.current_asset.clone()));
        m.insert("summary", Value::Str(self.summary.clone()));
        m.insert("error", self.error.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null));
        m
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub ts_unix: u64,
    pub level: String,
    pub source: String,
    pub message: String,
}

impl LogEntry {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("ts_unix", Value::Int(self.ts_unix as i64));
        m.insert("level", Value::Str(self.level.clone()));
        m.insert("source", Value::Str(self.source.clone()));
        m.insert("message", Value::Str(self.message.clone()));
        m
    }
}

pub struct ConsoleState {
    pub started_at: Instant,
    pub assets_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub web_dir: PathBuf,
    pub jobs: Vec<JobRecord>,
    pub logs: VecDeque<LogEntry>,
    pub hot_watcher: hot_reload::AssetHotReloadWatcher,
    pub cui: CuiContext,
    pub next_job_seq: u64,
}

impl ConsoleState {
    pub fn new(root: &Path) -> Self {
        let assets_dir = root.join("assets");
        let dist_dir = root.join("dist");
        let web_dir = root.join("web");
        let mut st = Self {
            started_at: Instant::now(),
            assets_dir: assets_dir.clone(),
            dist_dir: dist_dir.clone(),
            web_dir,
            jobs: Vec::new(),
            logs: VecDeque::with_capacity(256),
            hot_watcher: hot_reload::AssetHotReloadWatcher::new(),
            cui: CuiContext::new(assets_dir, dist_dir),
            next_job_seq: 1,
        };
        st.log("INFO", "server", "XianForge Pure Rust Console Platform initialized");
        st
    }

    pub fn log(&mut self, level: &str, source: &str, msg: impl Into<String>) {
        if self.logs.len() >= 250 {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry {
            ts_unix: now_unix(),
            level: level.to_string(),
            source: source.to_string(),
            message: msg.into(),
        });
    }
}

pub(super) fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn serve_console(root: &Path, host: &str, port: u16) -> Result<(), String> {
    let addr = format!("{host}:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("Failed to bind {addr}: {e}"))?;
    let state = Arc::new(Mutex::new(ConsoleState::new(root)));

    println!("==================================================================");
    println!("  XianForge 2.0 — Pure Rust Asset Modeling & Console Platform");
    println!("  Console URL : http://{addr}/");
    println!("  Report URL  : http://{addr}/report");
    println!("  Rayon Cores : {}", rayon::current_num_threads());
    println!("  Press Ctrl+C to stop server");
    println!("==================================================================");

    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue; };
        let st = Arc::clone(&state);
        thread::spawn(move || {
            let _ = handle_connection(stream, st);
        });
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<ConsoleState>>) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
    let req = match read_http_request(&mut stream) {
        Ok(Some(r)) => r,
        _ => return Ok(()),
    };

    let (status, content_type, body) = route_request(&req, &state);
    let is_head = req.method == "HEAD";
    if status == 200 && !is_head {
        if let Some(ref rh) = req.range {
            if let Some((start, end)) = parse_byte_range(rh, body.len()) {
                write_http_response_full(
                    &mut stream,
                    206,
                    content_type,
                    &body[start..=end],
                    Some(format!("bytes {start}-{end}/{}", body.len())),
                    false,
                );
                return Ok(());
            } else {
                write_http_response_full(
                    &mut stream,
                    416,
                    "text/plain",
                    &[],
                    Some(format!("bytes */{}", body.len())),
                    false,
                );
                return Ok(());
            }
        }
    }
    write_http_response_full(&mut stream, status, content_type, &body, None, is_head);
    Ok(())
}
