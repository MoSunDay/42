//! Zero-dependency RFC 6455 WebSocket binary framing, handshake (SHA-1 + Base64),
//! and anti-OOM payload guard over Tokio async streams (compatible with Browser WASM WebSocket API).

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const WS_MAGIC_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
pub const MAX_WS_PAYLOAD_BYTES: usize = shared_proto::MAX_FRAME_PAYLOAD_BYTES + 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsOpcode {
    Continuation = 0x0,
    Text = 0x1,
    Binary = 0x2,
    Close = 0x8,
    Ping = 0x9,
    Pong = 0xA,
}

impl WsOpcode {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b & 0x0F {
            0x0 => Some(Self::Continuation),
            0x1 => Some(Self::Text),
            0x2 => Some(Self::Binary),
            0x8 => Some(Self::Close),
            0x9 => Some(Self::Ping),
            0xA => Some(Self::Pong),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsFrame {
    pub opcode: WsOpcode,
    pub payload: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum WsError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid websocket frame: {0}")]
    Protocol(String),
    #[error("frame payload {size} exceeds max {max} bytes")]
    PayloadTooLarge { size: usize, max: usize },
    #[error("websocket closed")]
    Closed,
}

/// Compute RFC 6455 `Sec-WebSocket-Accept` from `Sec-WebSocket-Key`.
pub fn compute_ws_accept_key(client_key: &str) -> String {
    let mut input = Vec::with_capacity(client_key.len() + WS_MAGIC_GUID.len());
    input.extend_from_slice(client_key.trim().as_bytes());
    input.extend_from_slice(WS_MAGIC_GUID.as_bytes());
    let digest = sha1(&input);
    base64_encode(&digest)
}

/// Read one complete RFC 6455 message (coalescing continuation frames and rejecting oversized frames
/// BEFORE allocating payload memory).
pub async fn read_ws_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    require_masked: bool,
) -> Result<WsFrame, WsError> {
    let mut assembled_opcode: Option<WsOpcode> = None;
    let mut assembled_payload: Vec<u8> = Vec::new();

    loop {
        let mut hdr = [0u8; 2];
        match reader.read_exact(&mut hdr).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(WsError::Closed),
            Err(e) => return Err(WsError::Io(e)),
        }

        let fin = (hdr[0] & 0x80) != 0;
        let opcode = WsOpcode::from_byte(hdr[0])
            .ok_or_else(|| WsError::Protocol(format!("unknown opcode 0x{:x}", hdr[0] & 0x0F)))?;
        let masked = (hdr[1] & 0x80) != 0;
        if require_masked && !masked {
            return Err(WsError::Protocol("client frame must be masked per RFC 6455".into()));
        }

        let len7 = (hdr[1] & 0x7F) as usize;
        let payload_len: usize = match len7 {
            0..=125 => len7,
            126 => {
                let mut ext = [0u8; 2];
                reader.read_exact(&mut ext).await?;
                u16::from_be_bytes(ext) as usize
            }
            127 => {
                let mut ext = [0u8; 8];
                reader.read_exact(&mut ext).await?;
                let raw = u64::from_be_bytes(ext);
                if raw > MAX_WS_PAYLOAD_BYTES as u64 {
                    return Err(WsError::PayloadTooLarge {
                        size: raw.min(usize::MAX as u64) as usize,
                        max: MAX_WS_PAYLOAD_BYTES,
                    });
                }
                raw as usize
            }
            _ => unreachable!(),
        };

        if assembled_payload.len().saturating_add(payload_len) > MAX_WS_PAYLOAD_BYTES {
            return Err(WsError::PayloadTooLarge {
                size: assembled_payload.len().saturating_add(payload_len),
                max: MAX_WS_PAYLOAD_BYTES,
            });
        }

        let mask_key = if masked {
            let mut m = [0u8; 4];
            reader.read_exact(&mut m).await?;
            Some(m)
        } else {
            None
        };

        let mut chunk = vec![0u8; payload_len];
        if payload_len > 0 {
            reader.read_exact(&mut chunk).await?;
            if let Some(m) = mask_key {
                for (i, b) in chunk.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
        }

        // Control frames may be interleaved and are never fragmented
        if matches!(opcode, WsOpcode::Close | WsOpcode::Ping | WsOpcode::Pong) {
            return Ok(WsFrame {
                opcode,
                payload: chunk,
            });
        }

        match opcode {
            WsOpcode::Continuation => {
                if assembled_opcode.is_none() {
                    return Err(WsError::Protocol("unexpected continuation frame".into()));
                }
                assembled_payload.extend_from_slice(&chunk);
            }
            WsOpcode::Binary | WsOpcode::Text => {
                if assembled_opcode.is_some() {
                    return Err(WsError::Protocol("nested data frame before FIN".into()));
                }
                assembled_opcode = Some(opcode);
                assembled_payload = chunk;
            }
            _ => {}
        }

        if fin {
            return Ok(WsFrame {
                opcode: assembled_opcode.unwrap_or(WsOpcode::Binary),
                payload: assembled_payload,
            });
        }
    }
}

/// Write a single FIN RFC 6455 frame (`mask_key = None` for server->client, `Some(...)` for client->server).
pub async fn write_ws_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    opcode: WsOpcode,
    payload: &[u8],
    mask_key: Option<[u8; 4]>,
) -> Result<(), WsError> {
    if payload.len() > MAX_WS_PAYLOAD_BYTES {
        return Err(WsError::PayloadTooLarge {
            size: payload.len(),
            max: MAX_WS_PAYLOAD_BYTES,
        });
    }

    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode as u8));
    let mask_bit = if mask_key.is_some() { 0x80 } else { 0x00 };
    let len = payload.len();
    if len <= 125 {
        header.push(mask_bit | (len as u8));
    } else if len <= u16::MAX as usize {
        header.push(mask_bit | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(mask_bit | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }

    if let Some(mask) = mask_key {
        header.extend_from_slice(&mask);
        let mut masked_body = payload.to_vec();
        for (i, b) in masked_body.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
        writer.write_all(&header).await?;
        if !masked_body.is_empty() {
            writer.write_all(&masked_body).await?;
        }
    } else {
        writer.write_all(&header).await?;
        if !payload.is_empty() {
            writer.write_all(payload).await?;
        }
    }
    writer.flush().await?;
    Ok(())
}

// ============================================================================
// Pure-Rust FIPS 180-4 SHA-1 (solely for RFC 6455 handshake) & RFC 4648 Base64
// ============================================================================

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.as_chunks::<64>().0 {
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
    for (i, word) in [h0, h1, h2, h3, h4].into_iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
