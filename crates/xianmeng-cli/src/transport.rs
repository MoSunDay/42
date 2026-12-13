//! Lightweight pure-Rust async RFC 6455 binary WebSocket client & local session persistence
//! for `xianmeng-cli` (zero external WS crates; shares `shared-proto` wire frames 1:1).

use std::path::Path;
use std::time::Duration;

use game_core::sha256;
use serde::{Deserialize, Serialize};
use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub server: String,
    pub token: String,
    pub username: Option<String>,
    pub char_id: Option<u64>,
}

impl SavedSession {
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read session file '{}': {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("invalid session file '{}': {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create session dir: {e}"))?;
            }
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize session failed: {e}"))?;
        std::fs::write(path, body)
            .map_err(|e| format!("failed to write session file '{}': {e}", path.display()))
    }
}

pub struct CliWsClient {
    stream: TcpStream,
    seq: u32,
}

impl CliWsClient {
    pub async fn connect(server_addr: &str) -> Result<Self, String> {
        let addr = server_addr
            .strip_prefix("ws://")
            .unwrap_or(server_addr)
            .split('/')
            .next()
            .unwrap_or(server_addr);

        let mut stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .map_err(|_| format!("connect timeout to {addr}"))?
            .map_err(|e| format!("connect to {addr} failed: {e}"))?;
        let _ = stream.set_nodelay(true);

        let nonce = base64_encode(&[9, 1, 8, 2, 7, 3, 6, 4, 5, 10, 11, 12, 13, 14, 15, 16]);
        let expected_accept = compute_ws_accept_key(&nonce);
        let req = format!(
            "GET /ws HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {nonce}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("ws handshake write failed: {e}"))?;
        stream
            .flush()
            .await
            .map_err(|e| format!("ws handshake flush failed: {e}"))?;

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader
            .read_line(&mut status)
            .await
            .map_err(|e| format!("ws handshake read failed: {e}"))?;
        if !status.contains("101") {
            return Err(format!("ws upgrade rejected: {}", status.trim()));
        }
        let mut got_accept = None;
        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .await
                .map_err(|e| format!("ws header read failed: {e}"))?;
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                    got_accept = Some(v.trim().to_string());
                }
            }
        }
        if got_accept.as_deref() != Some(expected_accept.as_str()) {
            return Err("ws Sec-WebSocket-Accept mismatch".into());
        }

        Ok(Self {
            stream: reader.into_inner(),
            seq: 1,
        })
    }

    pub async fn send_msg(&mut self, msg: &ClientMsg) -> Result<(), String> {
        let payload =
            encode_frame(self.seq, msg).map_err(|e| format!("frame encode failed: {e}"))?;
        let mask = self.seq.wrapping_mul(0x9E37_79B9).to_be_bytes();
        self.seq = self.seq.wrapping_add(1);
        write_ws_frame(&mut self.stream, 0x2, &payload, Some(mask)).await
    }

    pub async fn recv_msg(&mut self) -> Result<ServerMsg, String> {
        loop {
            let (opcode, payload) = read_ws_frame(&mut self.stream).await?;
            match opcode {
                0x2 => {
                    let (_hdr, msg) = decode_frame::<ServerMsg>(&payload)
                        .map_err(|e| format!("frame decode failed: {e}"))?;
                    return Ok(msg);
                }
                0x9 => {
                    write_ws_frame(&mut self.stream, 0xA, &payload, Some([1, 2, 3, 4])).await?;
                }
                0x8 => return Err("websocket closed by server".into()),
                _ => continue,
            }
        }
    }

    pub async fn recv_msg_timeout(&mut self, timeout: Duration) -> Result<Option<ServerMsg>, String> {
        match tokio::time::timeout(timeout, self.recv_msg()).await {
            Ok(Ok(m)) => Ok(Some(m)),
            Ok(Err(e)) => Err(e),
            Err(_) => Ok(None),
        }
    }

    pub async fn close(mut self) {
        let _ = write_ws_frame(&mut self.stream, 0x8, &[], Some([0x11, 0x22, 0x33, 0x44])).await;
    }
}

async fn write_ws_frame(
    stream: &mut TcpStream,
    opcode: u8,
    payload: &[u8],
    mask_key: Option<[u8; 4]>,
) -> Result<(), String> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0F));
    let mask_bit = if mask_key.is_some() { 0x80 } else { 0x00 };
    let len = payload.len();
    if len <= 125 {
        header.push(mask_bit | (len as u8));
    } else if len <= 65_535 {
        header.push(mask_bit | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(mask_bit | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    if let Some(m) = mask_key {
        header.extend_from_slice(&m);
        stream
            .write_all(&header)
            .await
            .map_err(|e| format!("ws write header failed: {e}"))?;
        let mut masked = payload.to_vec();
        for (i, b) in masked.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
        stream
            .write_all(&masked)
            .await
            .map_err(|e| format!("ws write payload failed: {e}"))?;
    } else {
        stream
            .write_all(&header)
            .await
            .map_err(|e| format!("ws write header failed: {e}"))?;
        stream
            .write_all(payload)
            .await
            .map_err(|e| format!("ws write payload failed: {e}"))?;
    }
    stream
        .flush()
        .await
        .map_err(|e| format!("ws flush failed: {e}"))
}

async fn read_ws_frame(stream: &mut TcpStream) -> Result<(u8, Vec<u8>), String> {
    let mut b2 = [0u8; 2];
    stream
        .read_exact(&mut b2)
        .await
        .map_err(|e| format!("ws read header failed: {e}"))?;
    let opcode = b2[0] & 0x0F;
    let masked = (b2[1] & 0x80) != 0;
    let len_code = b2[1] & 0x7F;
    let len: usize = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut ext = [0u8; 2];
            stream
                .read_exact(&mut ext)
                .await
                .map_err(|e| format!("ws read len16 failed: {e}"))?;
            u16::from_be_bytes(ext) as usize
        }
        127 => {
            let mut ext = [0u8; 8];
            stream
                .read_exact(&mut ext)
                .await
                .map_err(|e| format!("ws read len64 failed: {e}"))?;
            u64::from_be_bytes(ext) as usize
        }
        _ => unreachable!(),
    };
    if len > 4 * 1024 * 1024 {
        return Err(format!("ws frame too large: {len} bytes"));
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        stream
            .read_exact(&mut m)
            .await
            .map_err(|e| format!("ws read mask failed: {e}"))?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream
            .read_exact(&mut payload)
            .await
            .map_err(|e| format!("ws read payload failed: {e}"))?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Ok((opcode, payload))
}

/// Pure-Rust SHA-1 (RFC 6455 Sec-WebSocket-Accept only) + Base64.
fn compute_ws_accept_key(key: &str) -> String {
    let mut input = Vec::with_capacity(key.len() + WS_GUID.len());
    input.extend_from_slice(key.as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    let _ = sha256(&[]); // touch game_core cleanly
    let digest = sha1(&input);
    base64_encode(&digest)
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
