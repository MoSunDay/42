//! HTTP/1.1 request parsing, response framing, static file serving, and HTML partial expansion.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Component, Path, PathBuf};

use crate::core::data::Value;

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub range: Option<String>,
    pub body: Vec<u8>,
}

pub fn parse_byte_range(header: &str, total: usize) -> Option<(usize, usize)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (s_part, e_part) = first.split_once('-')?;
    if s_part.is_empty() {
        // Suffix byte range: bytes=-500
        let suffix: usize = e_part.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: usize = s_part.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e_part.trim().is_empty() {
        total - 1
    } else {
        e_part.trim().parse::<usize>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

pub(super) fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, String> {
    let mut reader = BufReader::new(stream);
    let mut first_line = String::new();
    let n = reader.read_line(&mut first_line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_uppercase();
    let raw_target = parts[1];
    let (raw_path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q.to_string()),
        None => (raw_target, String::new()),
    };
    let path = url_decode(raw_path);

    let mut content_len = 0usize;
    let mut range: Option<String> = None;
    loop {
        let mut line = String::new();
        let read_n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if read_n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if k.trim().eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }

    let mut body = vec![0u8; content_len.min(16 * 1024 * 1024)];
    if !body.is_empty() {
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    }
    Ok(Some(HttpRequest { method, path, query, range, body }))
}

pub(super) fn write_http_response_full(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    content_range: Option<String>,
    head_only: bool,
) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        _ => "Internal Server Error",
    };
    let range_hdr = match content_range {
        Some(cr) => format!("Content-Range: {cr}\r\n"),
        None => String::new(),
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{range_hdr}Cache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Range\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    if !head_only && !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

pub(super) fn json_ok(v: Value) -> (u16, &'static str, Vec<u8>) {
    (200, "application/json; charset=utf-8", v.to_json_compact().into_bytes())
}

pub(super) fn json_err(status: u16, msg: impl Into<String>) -> (u16, &'static str, Vec<u8>) {
    let mut m = Value::empty_map();
    m.insert("ok", Value::Bool(false));
    m.insert("error", Value::Str(msg.into()));
    (status, "application/json; charset=utf-8", m.to_json_compact().into_bytes())
}

/// Replaces every `<!-- @include REL_PATH -->` with UTF-8 contents of `web_dir.join(rel_path)`.
///
/// Only relative `.html` paths containing no `..` and no leading `/` are expanded;
/// invalid paths or missing files are left unchanged.
pub(crate) fn expand_html_includes(web_dir: &Path, html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 4..];
        let Some(end) = after_open.find("-->") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let full_comment = &rest[start..start + 4 + end + 3];
        let inner = after_open[..end].trim();
        let replaced = parse_include_rel_path(inner)
            .and_then(|rel| fs::read_to_string(web_dir.join(rel)).ok());
        match replaced {
            Some(content) => out.push_str(&content),
            None => out.push_str(full_comment),
        }
        rest = &after_open[end + 3..];
    }
    out.push_str(rest);
    out
}

fn parse_include_rel_path(inner: &str) -> Option<&str> {
    let after_tag = inner.strip_prefix("@include")?;
    if !after_tag.chars().next().is_some_and(|c| c.is_whitespace()) {
        return None;
    }
    let rel = after_tag.trim();
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.contains("..")
        || rel.contains('\\')
        || !rel.ends_with(".html")
    {
        return None;
    }
    let mut has_normal = false;
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            _ => return None,
        }
    }
    if has_normal { Some(rel) } else { None }
}

pub(super) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in clean {
        if b == b'=' {
            break;
        }
        let v = val(b).ok_or_else(|| format!("Invalid base64 char '{}'", b as char))?;
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub(super) fn serve_safe_subpath(base: &Path, rel: &str) -> (u16, &'static str, Vec<u8>) {
    let mut clean = PathBuf::new();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            _ => return json_err(400, "Invalid path traversal"),
        }
    }
    serve_file(&base.join(clean))
}

pub(super) fn serve_file(path: &Path) -> (u16, &'static str, Vec<u8>) {
    let Ok(bytes) = fs::read(path) else {
        return (404, "text/plain; charset=utf-8", format!("Not found: {}", path.display()).into_bytes());
    };
    let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "yaml" | "yml" => "text/yaml; charset=utf-8",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "glb" => "model/gltf-binary",
        "obj" => "text/plain; charset=utf-8",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    };
    (200, mime, bytes)
}

pub(super) fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(dir) else { return 0; };
    let mut total = 0u64;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            total += dir_size_bytes(&p);
        } else if let Ok(m) = e.metadata() {
            total += m.len();
        }
    }
    total
}

pub(super) fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
