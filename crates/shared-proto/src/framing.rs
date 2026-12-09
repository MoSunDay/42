//! Length-prefixed binary wire framing with protocol version check & anti-OOM max frame guard.
//!
//! Layout: `[u32 BE payload_len][u16 BE protocol_version][u32 BE seq][bincode payload]`

use serde::{de::DeserializeOwned, Serialize};
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 1;
pub const FRAME_HEADER_LEN: usize = 10; // 4 (len) + 2 (version) + 4 (seq)
pub const MAX_FRAME_PAYLOAD_BYTES: usize = 512 * 1024; // 512 KiB anti-OOM hard cap

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u16,
    pub seq: u32,
    pub payload_len: u32,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtoError {
    #[error("frame truncated: need {needed} bytes, got {available}")]
    TruncatedFrame { needed: usize, available: usize },
    #[error("frame payload too large: {size} bytes exceeds max {max} bytes")]
    FrameTooLarge { size: usize, max: usize },
    #[error("protocol version mismatch: expected {expected}, got {actual}")]
    VersionMismatch { expected: u16, actual: u16 },
    #[error("codec error: {0}")]
    Codec(String),
}

pub fn encode_frame<T: Serialize>(seq: u32, msg: &T) -> Result<Vec<u8>, ProtoError> {
    let payload = bincode::serde::encode_to_vec(msg, bincode::config::standard())
        .map_err(|e| ProtoError::Codec(e.to_string()))?;
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload.len(),
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Inspect the 10-byte wire header without allocating payload memory (anti-OOM gate).
pub fn parse_header(bytes: &[u8]) -> Result<FrameHeader, ProtoError> {
    if bytes.len() < FRAME_HEADER_LEN {
        return Err(ProtoError::TruncatedFrame {
            needed: FRAME_HEADER_LEN,
            available: bytes.len(),
        });
    }
    let payload_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let version = u16::from_be_bytes([bytes[4], bytes[5]]);
    let seq = u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]);

    if version != PROTOCOL_VERSION {
        return Err(ProtoError::VersionMismatch {
            expected: PROTOCOL_VERSION,
            actual: version,
        });
    }
    if (payload_len as usize) > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload_len as usize,
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    Ok(FrameHeader {
        version,
        seq,
        payload_len,
    })
}

pub fn decode_frame<T: DeserializeOwned>(bytes: &[u8]) -> Result<(FrameHeader, T), ProtoError> {
    let hdr = parse_header(bytes)?;
    let total = FRAME_HEADER_LEN + hdr.payload_len as usize;
    if bytes.len() < total {
        return Err(ProtoError::TruncatedFrame {
            needed: total,
            available: bytes.len(),
        });
    }
    let payload = &bytes[FRAME_HEADER_LEN..total];
    let (msg, consumed): (T, usize) = bincode::serde::decode_from_slice(payload, bincode::config::standard())
        .map_err(|e| ProtoError::Codec(e.to_string()))?;
    if consumed != payload.len() {
        return Err(ProtoError::Codec(format!(
            "trailing payload bytes: consumed {consumed} of {}",
            payload.len()
        )));
    }
    Ok((hdr, msg))
}

/// Incremental stream decoder for TCP / WebSocket byte buffers.
/// Returns `Ok(None)` when waiting for more bytes; rejects oversized/mismatched headers immediately.
pub fn try_decode_stream_frame<T: DeserializeOwned>(
    buf: &mut Vec<u8>,
) -> Result<Option<(FrameHeader, T)>, ProtoError> {
    if buf.len() < FRAME_HEADER_LEN {
        return Ok(None);
    }
    let hdr = parse_header(buf)?;
    let total = FRAME_HEADER_LEN + hdr.payload_len as usize;
    if buf.len() < total {
        return Ok(None);
    }
    let decoded = decode_frame(&buf[..total])?;
    buf.drain(..total);
    Ok(Some(decoded))
}
