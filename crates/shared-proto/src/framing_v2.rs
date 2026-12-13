//! Wire Frame v2 authenticated binary envelope (`wasm32-unknown-unknown` & Native compatible).
//!
//! Layout (50-byte fixed big-endian header + payload):
//! `[u32 BE payload_len][u16 BE version=2][u16 BE flags][u64 BE seq][u16 BE key_epoch][32B auth_tag][payload]`

use serde::{de::DeserializeOwned, Serialize};

use crate::framing::{ProtoError, MAX_FRAME_PAYLOAD_BYTES, PROTOCOL_VERSION};

pub const PROTOCOL_VERSION_V2: u16 = 2;
/// 4 (len) + 2 (version) + 2 (flags) + 8 (seq) + 2 (key_epoch) + 32 (auth_tag) = 50 bytes.
pub const FRAME_V2_HEADER_LEN: usize = 50;

/// Bitflag: regular game business payload (`ClientMsg` / `ServerMsg`).
pub const FLAG_BUSINESS: u16 = 0x0001;
/// Bitflag: connection-level handshake control frame.
pub const FLAG_CONTROL_HANDSHAKE: u16 = 0x0002;
/// Bitflag: silent connection keepalive / liveness control frame.
pub const FLAG_CONTROL_KEEPALIVE: u16 = 0x0004;
/// Bitflag: transparent session key rotation control frame.
pub const FLAG_CONTROL_REKEY: u16 = 0x0008;
/// Bitflag: payload is wrapped with a 16-byte deterministic idempotency prefix.
pub const FLAG_HAS_IDEMPOTENCY: u16 = 0x0010;

/// Mask of all currently recognized v2 frame flags.
pub const KNOWN_V2_FLAGS_MASK: u16 = FLAG_BUSINESS
    | FLAG_CONTROL_HANDSHAKE
    | FLAG_CONTROL_KEEPALIVE
    | FLAG_CONTROL_REKEY
    | FLAG_HAS_IDEMPOTENCY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeaderV2 {
    pub payload_len: u32,
    pub version: u16,
    pub flags: u16,
    pub seq: u64,
    pub key_epoch: u16,
    pub auth_tag: [u8; 32],
}

/// Inspect the protocol version field (`bytes[4..6]`) of an incoming v1 or v2 wire frame
/// without allocating payload memory.
pub fn peek_frame_version(bytes: &[u8]) -> Result<u16, ProtoError> {
    if bytes.len() < 6 {
        return Err(ProtoError::TruncatedFrame {
            needed: 6,
            available: bytes.len(),
        });
    }
    let version = u16::from_be_bytes([bytes[4], bytes[5]]);
    if version != PROTOCOL_VERSION && version != PROTOCOL_VERSION_V2 {
        return Err(ProtoError::VersionMismatch {
            expected: PROTOCOL_VERSION_V2,
            actual: version,
        });
    }
    Ok(version)
}

/// Serialize a payload into canonical bincode bytes subject to the 512 KiB anti-OOM ceiling.
pub fn encode_bincode_payload<T: Serialize>(msg: &T) -> Result<Vec<u8>, ProtoError> {
    let payload = bincode::serde::encode_to_vec(msg, bincode::config::standard())
        .map_err(|e| ProtoError::Codec(e.to_string()))?;
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload.len(),
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    Ok(payload)
}

/// Decode a canonical bincode payload ensuring zero trailing garbage bytes.
pub fn decode_bincode_payload<T: DeserializeOwned>(payload: &[u8]) -> Result<T, ProtoError> {
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload.len(),
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    let (msg, consumed): (T, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::standard())
            .map_err(|e| ProtoError::Codec(e.to_string()))?;
    if consumed != payload.len() {
        return Err(ProtoError::Codec(format!(
            "trailing payload bytes: consumed {consumed} of {}",
            payload.len()
        )));
    }
    Ok(msg)
}

/// Pack a raw payload and precomputed 32-byte auth tag into a Wire Frame v2 envelope.
pub fn encode_raw_frame_v2(
    flags: u16,
    seq: u64,
    key_epoch: u16,
    auth_tag: [u8; 32],
    payload: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload.len(),
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    if (flags & !KNOWN_V2_FLAGS_MASK) != 0 {
        return Err(ProtoError::Codec(format!(
            "unknown v2 frame flags: 0x{flags:04x}"
        )));
    }
    let mut out = Vec::with_capacity(FRAME_V2_HEADER_LEN + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&PROTOCOL_VERSION_V2.to_be_bytes());
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&key_epoch.to_be_bytes());
    out.extend_from_slice(&auth_tag);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Parse and validate the 50-byte Wire Frame v2 header without allocating payload memory.
pub fn parse_header_v2(bytes: &[u8]) -> Result<FrameHeaderV2, ProtoError> {
    if bytes.len() < FRAME_V2_HEADER_LEN {
        return Err(ProtoError::TruncatedFrame {
            needed: FRAME_V2_HEADER_LEN,
            available: bytes.len(),
        });
    }
    let payload_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let version = u16::from_be_bytes([bytes[4], bytes[5]]);
    let flags = u16::from_be_bytes([bytes[6], bytes[7]]);
    let seq = u64::from_be_bytes([
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    ]);
    let key_epoch = u16::from_be_bytes([bytes[16], bytes[17]]);

    if version != PROTOCOL_VERSION_V2 {
        return Err(ProtoError::VersionMismatch {
            expected: PROTOCOL_VERSION_V2,
            actual: version,
        });
    }
    if (payload_len as usize) > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: payload_len as usize,
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    if (flags & !KNOWN_V2_FLAGS_MASK) != 0 {
        return Err(ProtoError::Codec(format!(
            "unknown v2 frame flags: 0x{flags:04x}"
        )));
    }
    let mut auth_tag = [0u8; 32];
    auth_tag.copy_from_slice(&bytes[18..50]);

    Ok(FrameHeaderV2 {
        payload_len,
        version,
        flags,
        seq,
        key_epoch,
        auth_tag,
    })
}

/// Decode a complete raw Wire Frame v2 slice, returning the validated header and payload slice.
pub fn decode_raw_frame_v2(bytes: &[u8]) -> Result<(FrameHeaderV2, &[u8]), ProtoError> {
    let hdr = parse_header_v2(bytes)?;
    let total = FRAME_V2_HEADER_LEN + hdr.payload_len as usize;
    if bytes.len() < total {
        return Err(ProtoError::TruncatedFrame {
            needed: total,
            available: bytes.len(),
        });
    }
    if bytes.len() > total {
        return Err(ProtoError::Codec(format!(
            "trailing bytes after v2 frame: got {}, expected {total}",
            bytes.len()
        )));
    }
    Ok((hdr, &bytes[FRAME_V2_HEADER_LEN..total]))
}

/// Incremental stream decoder for Wire Frame v2 buffers.
pub fn try_decode_stream_raw_v2(
    buf: &mut Vec<u8>,
) -> Result<Option<(FrameHeaderV2, Vec<u8>)>, ProtoError> {
    if buf.len() < FRAME_V2_HEADER_LEN {
        return Ok(None);
    }
    let hdr = parse_header_v2(buf)?;
    let total = FRAME_V2_HEADER_LEN + hdr.payload_len as usize;
    if buf.len() < total {
        return Ok(None);
    }
    let payload = buf[FRAME_V2_HEADER_LEN..total].to_vec();
    buf.drain(..total);
    Ok(Some((hdr, payload)))
}

/// Compute the canonical 18-byte authenticated header prefix (`bytes[0..18]`: len|ver|flags|seq|epoch)
/// that authentication tags must cover alongside the payload and session context.
pub fn v2_header_auth_prefix(hdr: &FrameHeaderV2) -> [u8; 18] {
    let mut out = [0u8; 18];
    out[0..4].copy_from_slice(&hdr.payload_len.to_be_bytes());
    out[4..6].copy_from_slice(&hdr.version.to_be_bytes());
    out[6..8].copy_from_slice(&hdr.flags.to_be_bytes());
    out[8..16].copy_from_slice(&hdr.seq.to_be_bytes());
    out[16..18].copy_from_slice(&hdr.key_epoch.to_be_bytes());
    out
}
