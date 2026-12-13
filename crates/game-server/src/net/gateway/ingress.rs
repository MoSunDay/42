//! Gateway ingress security guards: per-IP concurrency cap (RAII), trusted reverse-proxy
//! IP/TLS resolution, bounded HTTP header reading, and slowloris timeout enforcement.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;

use crate::net::rfc6455::WsError;

pub const MAX_HTTP_HEADER_BYTES: usize = 8 * 1024;
pub const MAX_HTTP_HEADER_LINES: usize = 64;

/// Thread-safe per-IP active connection limiter with automatic RAII release on drop.
#[derive(Default)]
pub struct IpConnTracker {
    counts: Mutex<HashMap<IpAddr, usize>>,
}

pub struct IpConnGuard<'a> {
    tracker: &'a IpConnTracker,
    ip: IpAddr,
}

impl Drop for IpConnGuard<'_> {
    fn drop(&mut self) {
        let mut map = self.tracker.counts.lock().unwrap();
        if let Some(c) = map.get_mut(&self.ip) {
            if *c <= 1 {
                map.remove(&self.ip);
            } else {
                *c -= 1;
            }
        }
    }
}

impl IpConnTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attempt to acquire a connection slot for `ip`.
    /// `max_per_ip == 0` disables capping (useful for local loopback scale tests).
    pub fn try_acquire(&self, ip: IpAddr, max_per_ip: usize) -> Option<IpConnGuard<'_>> {
        let mut map = self.counts.lock().unwrap();
        let entry = map.entry(ip).or_insert(0);
        if max_per_ip > 0 && *entry >= max_per_ip {
            return None;
        }
        *entry += 1;
        Some(IpConnGuard { tracker: self, ip })
    }

    pub fn active_for_ip(&self, ip: IpAddr) -> usize {
        self.counts.lock().unwrap().get(&ip).copied().unwrap_or(0)
    }
}

/// Resolved client ingress identity after trusted reverse-proxy header validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedClientIngress {
    pub effective_ip: IpAddr,
    pub via_trusted_tls_proxy: bool,
}

/// Resolve the authoritative client IP and TLS termination flag.
///
/// `X-Forwarded-For` and `X-Forwarded-Proto` are ONLY honored when `peer_ip` matches
/// `trusted_proxies`; untrusted peers cannot spoof client IPs or TLS headers.
pub fn resolve_client_ingress(
    peer_ip: IpAddr,
    headers: &HashMap<String, String>,
    trusted_proxies: &[IpAddr],
) -> ResolvedClientIngress {
    let is_trusted_proxy = trusted_proxies.contains(&peer_ip);
    if !is_trusted_proxy {
        return ResolvedClientIngress {
            effective_ip: peer_ip,
            via_trusted_tls_proxy: false,
        };
    }

    let effective_ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.split(',').next())
        .and_then(|first| first.trim().parse::<IpAddr>().ok())
        .unwrap_or(peer_ip);

    let via_trusted_tls_proxy = headers
        .get("x-forwarded-proto")
        .is_some_and(|p| p.eq_ignore_ascii_case("https") || p.eq_ignore_ascii_case("wss"));

    ResolvedClientIngress {
        effective_ip,
        via_trusted_tls_proxy,
    }
}

/// Compute a 16-byte deterministic non-reversible hash of an IP address for collusion rules.
pub fn hash_source_ip(ip: IpAddr) -> [u8; 16] {
    let raw = match ip {
        IpAddr::V4(v4) => {
            let mut b = [0u8; 17];
            b[0] = 4;
            b[1..5].copy_from_slice(&v4.octets());
            b
        }
        IpAddr::V6(v6) => {
            let mut b = [0u8; 17];
            b[0] = 6;
            b[1..17].copy_from_slice(&v6.octets());
            b
        }
    };
    let digest = shared_proto::compute_sha256(&raw);
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

pub struct ParsedHttpHead {
    pub method: String,
    pub raw_path: String,
    pub headers: HashMap<String, String>,
}

/// Read HTTP/1.1 request line + headers with strict total-byte cap (`8 KiB`) and slowloris timeout.
pub async fn read_http_head_bounded(
    reader: &mut BufReader<TcpStream>,
    timeout: Duration,
) -> Result<Option<ParsedHttpHead>, WsError> {
    let read_fut = async {
        let mut total_bytes = 0usize;
        let mut request_line = String::new();
        let n = reader.read_line(&mut request_line).await?;
        if n == 0 {
            return Ok(None);
        }
        total_bytes += n;
        if total_bytes > MAX_HTTP_HEADER_BYTES {
            return Err(WsError::Protocol("HTTP request line exceeds 8 KiB cap".into()));
        }
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        if parts.len() < 2 {
            return Err(WsError::Protocol("malformed HTTP request line".into()));
        }
        let method = parts[0].to_string();
        let raw_path = parts[1].split('?').next().unwrap_or("/").to_string();

        let mut headers = HashMap::new();
        for _ in 0..MAX_HTTP_HEADER_LINES {
            let mut line = String::new();
            let r = reader.read_line(&mut line).await?;
            if r == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            total_bytes += r;
            if total_bytes > MAX_HTTP_HEADER_BYTES {
                return Err(WsError::Protocol("HTTP headers exceed 8 KiB cap".into()));
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        Ok(Some(ParsedHttpHead {
            method,
            raw_path,
            headers,
        }))
    };

    tokio::time::timeout(timeout, read_fut)
        .await
        .map_err(|_| WsError::Protocol("HTTP handshake header timeout".into()))?
}
