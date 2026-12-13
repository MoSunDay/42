//! Minimal async RFC 6455 Binary WebSocket test & native client.

use std::net::SocketAddr;

use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::net::rfc6455::{
    base64_encode, compute_ws_accept_key, read_ws_frame, write_ws_frame, WsError, WsOpcode,
};


pub struct WsBinaryClient {
    stream: TcpStream,
    seq: u32,
}

impl WsBinaryClient {
    pub async fn connect(addr: SocketAddr) -> Result<Self, WsError> {
        let mut stream = TcpStream::connect(addr).await?;
        let _ = stream.set_nodelay(true);

        let nonce = base64_encode(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let expected_accept = compute_ws_accept_key(&nonce);
        let req = format!(
            "GET /ws HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {nonce}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await?;
        stream.flush().await?;

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).await?;
        if !status.contains("101") {
            return Err(WsError::Protocol(format!("unexpected handshake status: {status}")));
        }
        let mut got_accept = None;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).await?;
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
            return Err(WsError::Protocol("Sec-WebSocket-Accept mismatch".into()));
        }

        Ok(Self {
            stream: reader.into_inner(),
            seq: 1,
        })
    }

    pub async fn send_msg(&mut self, msg: &ClientMsg) -> Result<(), WsError> {
        let payload = encode_frame(self.seq, msg)
            .map_err(|e| WsError::Protocol(format!("encode frame failed: {e}")))?;
        let mask = self.seq.wrapping_mul(0x9E37_79B9).to_be_bytes();
        self.seq = self.seq.wrapping_add(1);
        write_ws_frame(&mut self.stream, WsOpcode::Binary, &payload, Some(mask)).await
    }

    pub async fn recv_msg(&mut self) -> Result<ServerMsg, WsError> {
        loop {
            let frame = read_ws_frame(&mut self.stream, false).await?;
            match frame.opcode {
                WsOpcode::Binary => {
                    let (_hdr, msg) = decode_frame::<ServerMsg>(&frame.payload)
                        .map_err(|e| WsError::Protocol(format!("decode frame failed: {e}")))?;
                    return Ok(msg);
                }
                WsOpcode::Ping => {
                    write_ws_frame(&mut self.stream, WsOpcode::Pong, &frame.payload, Some([1, 2, 3, 4]))
                        .await?;
                }
                WsOpcode::Close => return Err(WsError::Closed),
                _ => continue,
            }
        }
    }

    pub async fn close(mut self) {
        let _ = write_ws_frame(&mut self.stream, WsOpcode::Close, &[], Some([0x12, 0x34, 0x56, 0x78])).await;
    }
}
