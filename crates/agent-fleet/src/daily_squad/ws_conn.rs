//! Cancel-safe split binary WebSocket connection & character bootstrap for the
//! event-driven Daily Squad runtime.
//!
//! Uses `TcpStream::into_split()` + dedicated reader/writer tasks so awaiting `recv()` inside
//! `tokio::select!` is 100% cancel-safe without risking partially-read RFC 6455 frames.

use std::time::Duration;

use game_data::ClassId;
use game_server::net::rfc6455::{
    base64_encode, compute_ws_accept_key, read_ws_frame, write_ws_frame, WsOpcode,
};
use shared_proto::{
    decode_frame, encode_frame, AgentEventKind, AutoCombatPreset, CharSnapshot, ClientMsg,
    GameErrorCode, ServerMsg,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// Identity & sect specification for launching one headless Daily Squad agent.
#[derive(Debug, Clone)]
pub struct AgentAccountSpec {
    pub agent_idx: usize,
    pub username: String,
    pub password: String,
    pub char_name: String,
    pub class_id: ClassId,
    pub initial_map: String,
}

enum OutFrame {
    Msg(ClientMsg),
    Pong(Vec<u8>),
    Close,
}

/// Cancel-safe split RFC 6455 binary WebSocket client.
pub struct SplitWsConn {
    outbound_tx: mpsc::Sender<OutFrame>,
    inbound_rx: mpsc::Receiver<Result<ServerMsg, String>>,
    reader_task: tokio::task::JoinHandle<()>,
    writer_task: tokio::task::JoinHandle<()>,
}

impl SplitWsConn {
    /// Normalize `"host:port"` or `"ws://host:port/ws"` and perform RFC 6455 handshake.
    pub async fn connect(server: &str) -> Result<Self, String> {
        let trimmed = server
            .trim()
            .trim_start_matches("ws://")
            .trim_start_matches("wss://")
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        let host_port = trimmed.split('/').next().unwrap_or(trimmed).to_string();

        let mut stream = TcpStream::connect(&host_port)
            .await
            .map_err(|e| format!("tcp connect {host_port} failed: {e}"))?;
        let _ = stream.set_nodelay(true);

        let nonce = base64_encode(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let expected_accept = compute_ws_accept_key(&nonce);
        let req = format!(
            "GET /ws HTTP/1.1\r\n\
             Host: {host_port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {nonce}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.map_err(|e| format!("ws handshake write failed: {e}"))?;
        stream.flush().await.map_err(|e| format!("ws handshake flush failed: {e}"))?;

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).await.map_err(|e| format!("ws handshake read status failed: {e}"))?;
        if !status.contains("101") {
            return Err(format!("unexpected ws handshake status: {status}"));
        }
        let mut got_accept = None;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).await.map_err(|e| format!("ws handshake read header failed: {e}"))?;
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
            return Err("Sec-WebSocket-Accept mismatch".into());
        }

        let (rd, mut wr) = reader.into_inner().into_split();
        let (out_tx, mut out_rx) = mpsc::channel::<OutFrame>(128);
        let (in_tx, in_rx) = mpsc::channel::<Result<ServerMsg, String>>(256);

        let writer_task = tokio::spawn(async move {
            let mut seq: u32 = 1;
            while let Some(item) = out_rx.recv().await {
                let res = match item {
                    OutFrame::Msg(msg) => match encode_frame(seq, &msg) {
                        Ok(payload) => {
                            let mask = seq.wrapping_mul(0x9E37_79B9).to_be_bytes();
                            seq = seq.wrapping_add(1);
                            write_ws_frame(&mut wr, WsOpcode::Binary, &payload, Some(mask)).await
                        }
                        Err(_) => break,
                    },
                    OutFrame::Pong(p) => write_ws_frame(&mut wr, WsOpcode::Pong, &p, Some([1, 2, 3, 4])).await,
                    OutFrame::Close => {
                        let _ = write_ws_frame(&mut wr, WsOpcode::Close, &[], Some([9, 8, 7, 6])).await;
                        break;
                    }
                };
                if res.is_err() {
                    break;
                }
            }
        });

        let pong_tx = out_tx.clone();
        let reader_task = tokio::spawn(async move {
            let mut rd = rd;
            loop {
                match read_ws_frame(&mut rd, false).await {
                    Ok(frame) => match frame.opcode {
                        WsOpcode::Binary => match decode_frame::<ServerMsg>(&frame.payload) {
                            Ok((_hdr, msg)) => {
                                if in_tx.send(Ok(msg)).await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = in_tx.send(Err(format!("decode frame failed: {e}"))).await;
                                break;
                            }
                        },
                        WsOpcode::Ping => {
                            let _ = pong_tx.try_send(OutFrame::Pong(frame.payload));
                        }
                        WsOpcode::Close => {
                            let _ = in_tx.send(Err("ws closed by peer".into())).await;
                            break;
                        }
                        _ => continue,
                    },
                    Err(e) => {
                        let _ = in_tx.send(Err(format!("ws read error: {e}"))).await;
                        break;
                    }
                }
            }
        });

        Ok(Self { outbound_tx: out_tx, inbound_rx: in_rx, reader_task, writer_task })
    }

    pub async fn send(&self, msg: ClientMsg) -> Result<(), String> {
        self.outbound_tx
            .send(OutFrame::Msg(msg))
            .await
            .map_err(|_| "ws writer channel closed".to_string())
    }

    /// 100% cancel-safe receive for `tokio::select!`.
    pub async fn recv(&mut self) -> Option<Result<ServerMsg, String>> {
        self.inbound_rx.recv().await
    }

    pub async fn recv_timeout(&mut self, dur: Duration) -> Result<ServerMsg, String> {
        match tokio::time::timeout(dur, self.inbound_rx.recv()).await {
            Ok(Some(res)) => res,
            Ok(None) => Err("ws inbound channel closed".into()),
            Err(_) => Err("ws recv timed out".into()),
        }
    }

    pub async fn close(self) {
        let _ = self.outbound_tx.send(OutFrame::Close).await;
        self.reader_task.abort();
        let _ = tokio::time::timeout(Duration::from_millis(150), self.writer_task).await;
    }

    /// Abruptly drop TCP tasks without sending Close frame (for chaos disconnect tests).
    pub fn abort_immediately(self) {
        self.reader_task.abort();
        self.writer_task.abort();
    }
}

/// Register (or login if account already exists), create character if needed, enter map,
/// enable balanced auto-combat, and subscribe to strategic + squad events.
pub async fn authenticate_and_enter(
    ws: &mut SplitWsConn,
    spec: &AgentAccountSpec,
) -> Result<(String, CharSnapshot), String> {
    let io_timeout = Duration::from_secs(8);
    ws.send(ClientMsg::Register {
        username: spec.username.clone(),
        password: spec.password.clone(),
    })
    .await?;

    let (token, has_char) = loop {
        match ws.recv_timeout(io_timeout).await? {
            ServerMsg::LoginOk { session_token, has_char } => break (session_token, has_char),
            ServerMsg::Error { code: GameErrorCode::AuthFailed | GameErrorCode::BadRequest, .. } =>
            {
                ws.send(ClientMsg::Login {
                    username: spec.username.clone(),
                    password: spec.password.clone(),
                })
                .await?;
            }
            ServerMsg::Error { code, message } => {
                return Err(format!("auth rejected ({code:?}): {message}"));
            }
            _ => continue,
        }
    };

    if !has_char {
        ws.send(ClientMsg::CreateChar {
            name: spec.char_name.clone(),
            class_id: spec.class_id,
        })
        .await?;
    }

    let snap = loop {
        match ws.recv_timeout(io_timeout).await? {
            ServerMsg::CharSnapshot(s) => break *s,
            ServerMsg::Error { code, message } => {
                return Err(format!("char bootstrap rejected ({code:?}): {message}"));
            }
            _ => continue,
        }
    };

    let map_id = if spec.initial_map.is_empty() { snap.map_id.clone() } else { spec.initial_map.clone() };
    ws.send(ClientMsg::EnterMap { map_id }).await?;
    loop {
        match ws.recv_timeout(io_timeout).await? {
            ServerMsg::MapEntered { .. } => break,
            ServerMsg::Error { code, message } => {
                return Err(format!("enter map rejected ({code:?}): {message}"));
            }
            _ => continue,
        }
    }

    configure_session_subscriptions(ws).await?;
    Ok((token, snap))
}

/// Reconnect an interrupted agent session via `ResumeSession`, re-enter map, and re-subscribe.
pub async fn reconnect_and_resume(
    server: &str,
    session_token: &str,
    map_id: &str,
) -> Result<(SplitWsConn, Option<CharSnapshot>), String> {
    let mut ws = SplitWsConn::connect(server).await?;
    let io_timeout = Duration::from_secs(6);
    ws.send(ClientMsg::ResumeSession { token: session_token.to_string() }).await?;

    let mut snap = None;
    loop {
        match ws.recv_timeout(io_timeout).await? {
            ServerMsg::LoginOk { has_char: false, .. } => break,
            ServerMsg::CharSnapshot(s) => {
                snap = Some(*s);
                break;
            }
            ServerMsg::Error { code, message } => {
                return Err(format!("resume rejected ({code:?}): {message}"));
            }
            _ => continue,
        }
    }
    ws.send(ClientMsg::EnterMap { map_id: map_id.to_string() }).await?;
    let _ = ws.recv_timeout(io_timeout).await;
    configure_session_subscriptions(&ws).await?;
    ws.send(ClientMsg::Party(shared_proto::PartyCommand::Query)).await?;
    Ok((ws, snap))
}

async fn configure_session_subscriptions(ws: &SplitWsConn) -> Result<(), String> {
    ws.send(ClientMsg::SetAutoCombat { preset: AutoCombatPreset::Balanced }).await?;
    ws.send(ClientMsg::SubscribeAgentEvents {
        kinds: vec![
            AgentEventKind::SGradeDrop,
            AgentEventKind::Ambush,
            AgentEventKind::WarCountdown,
            AgentEventKind::ChargeLow,
            AgentEventKind::QuotaDone,
            AgentEventKind::WorldRecruitMatch,
            AgentEventKind::PartyUpdated,
        ],
    })
    .await?;
    Ok(())
}
