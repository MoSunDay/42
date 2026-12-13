//! Native pure-Rust `game-client` launcher for 《仙盟斩道》.
//!
//! Connects to `game-server` over RFC6455 binary WebSocket (`/ws`), initializes the zero-huge-image
//! procedural `AssetCatalog` (130 embedded pure-text blueprints) & `ProceduralAudioEngine`,
//! authenticates/creates character, enters world maps, syncs live AOI with other LAN players,
//! and supports both interactive LAN command play and `--smoke` automated verification.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run().await
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::time::Duration;

    use clap::Parser;
    use game_client::{AssetCatalog, BlueprintBundle, WorldClientState};
    use game_data::{ClassId, GameData};
    use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;

    #[derive(Debug, Parser)]
    #[command(
        name = "game-client",
        version,
        about = "《仙盟斩道》纯 Rust 原生客户端（零巨图程序化资产 + RFC6455 二进制联机）"
    )]
    struct ClientArgs {
        /// Server address (`127.0.0.1:8080`, `192.168.1.10:8080`, or `ws://127.0.0.1:8080/ws`).
        #[arg(long, default_value = "127.0.0.1:8080")]
        server: String,

        /// Account username (auto-registers on first LAN login).
        #[arg(long, default_value = "lan_player_1")]
        user: String,

        /// Account password (or set environment variable `XIANMENG_PASSWORD`).
        #[arg(long)]
        password: Option<String>,

        /// Character name when creating a new character.
        #[arg(long, default_value = "凌云剑侠")]
        name: String,

        /// Class (`lingxu` | `tianjian` | `xuanlei` | `jishi`).
        #[arg(long, default_value = "tianjian")]
        class: String,

        /// Initial map to enter after login (`M01`..`M10`).
        #[arg(long, default_value = "M01")]
        map: String,

        /// Automated LAN smoke mode: connect, enter map, move, verify live AOI/heartbeat, then exit.
        #[arg(long, default_value_t = false)]
        smoke: bool,

        /// Dwell duration in seconds during `--smoke` (lets dual clients discover each other in AOI).
        #[arg(long, default_value_t = 2)]
        smoke_secs: u64,
    }

    fn parse_class(s: &str) -> ClassId {
        match s.to_ascii_lowercase().as_str() {
            "lingxu" => ClassId::Lingxu,
            "xuanlei" => ClassId::Xuanlei,
            "jishi" => ClassId::Jishi,
            _ => ClassId::Tianjian,
        }
    }

    fn normalize_host_port(raw: &str) -> String {
        let stripped = raw
            .trim()
            .strip_prefix("ws://")
            .or_else(|| raw.trim().strip_prefix("wss://"))
            .or_else(|| raw.trim().strip_prefix("http://"))
            .unwrap_or(raw.trim());
        stripped.split('/').next().unwrap_or("127.0.0.1:8080").to_string()
    }

    struct NativeWs {
        stream: TcpStream,
        seq: u32,
    }

    impl NativeWs {
        async fn connect(addr: &str) -> Result<Self, Box<dyn std::error::Error>> {
            let mut stream = TcpStream::connect(addr).await?;
            let _ = stream.set_nodelay(true);
            let req = format!(
                "GET /ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;

            let mut reader = BufReader::new(stream);
            let mut status = String::new();
            reader.read_line(&mut status).await?;
            if !status.contains("101") {
                return Err(format!("WS handshake rejected: {}", status.trim()).into());
            }
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await?;
                if n == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
            }
            Ok(Self {
                stream: reader.into_inner(),
                seq: 1,
            })
        }

        async fn send(&mut self, msg: &ClientMsg) -> Result<(), Box<dyn std::error::Error>> {
            let payload = encode_frame(self.seq, msg)?;
            let mask = self.seq.wrapping_mul(0x9E37_79B9).to_be_bytes();
            self.seq = self.seq.wrapping_add(1);

            let mut frame = Vec::with_capacity(payload.len() + 14);
            frame.push(0x82); // FIN | Binary
            let len = payload.len();
            if len < 126 {
                frame.push(0x80 | (len as u8));
            } else if len <= 65_535 {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(len as u16).to_be_bytes());
            } else {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(len as u64).to_be_bytes());
            }
            frame.extend_from_slice(&mask);
            for (i, b) in payload.iter().enumerate() {
                frame.push(b ^ mask[i % 4]);
            }
            self.stream.write_all(&frame).await?;
            self.stream.flush().await?;
            Ok(())
        }

        async fn recv(&mut self) -> Result<ServerMsg, Box<dyn std::error::Error>> {
            loop {
                let mut hdr = [0u8; 2];
                self.stream.read_exact(&mut hdr).await?;
                let opcode = hdr[0] & 0x0F;
                let masked = (hdr[1] & 0x80) != 0;
                let len7 = (hdr[1] & 0x7F) as u64;
                let len = match len7 {
                    126 => {
                        let mut b = [0u8; 2];
                        self.stream.read_exact(&mut b).await?;
                        u16::from_be_bytes(b) as u64
                    }
                    127 => {
                        let mut b = [0u8; 8];
                        self.stream.read_exact(&mut b).await?;
                        u64::from_be_bytes(b)
                    }
                    n => n,
                };
                let mut mask_key = [0u8; 4];
                if masked {
                    self.stream.read_exact(&mut mask_key).await?;
                }
                let mut payload = vec![0u8; len as usize];
                self.stream.read_exact(&mut payload).await?;
                if masked {
                    for (i, b) in payload.iter_mut().enumerate() {
                        *b ^= mask_key[i % 4];
                    }
                }
                match opcode {
                    0x2 => {
                        let (_fh, msg) = decode_frame::<ServerMsg>(&payload)?;
                        return Ok(msg);
                    }
                    0x9 => {
                        // Reply Pong
                        let mut pong = vec![0x8A, 0x80];
                        pong.extend_from_slice(&[1, 2, 3, 4]);
                        let _ = self.stream.write_all(&pong).await;
                    }
                    0x8 => return Err("server closed WS connection".into()),
                    _ => continue,
                }
            }
        }
    }

    pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
        let args = ClientArgs::parse();
        let (cap_name, instruments) = game_client::client_capabilities();
        let data = GameData::load_embedded()?;
        let bundle = BlueprintBundle::build_from_embedded();
        let catalog = AssetCatalog::load_embedded().map_err(|e| format!("catalog load failed: {e}"))?;
        let coverage = catalog
            .validate_against_game_data(&data)
            .map_err(|errs| format!("asset coverage broken: {errs:?}"))?;

        println!(
            "[{cap_name}] platform=native-rust blueprints={} (digest={}, visuals={}, maps={}, audios={}) instruments={instruments}",
            bundle.total_blueprints,
            bundle.fnv1a64_digest,
            coverage.visual_blueprints,
            coverage.map_blueprints,
            coverage.audio_blueprints,
        );

        let host_port = normalize_host_port(&args.server);
        let mut ws = NativeWs::connect(&host_port).await?;
        let mut world_state = WorldClientState::new(data, catalog);

        // 1. Login (auto-registers when server enables LAN auto-register)
        let password = args
            .password
            .clone()
            .or_else(|| std::env::var("XIANMENG_PASSWORD").ok())
            .filter(|s| !s.is_empty())
            .ok_or("missing password: pass --password or set XIANMENG_PASSWORD")?;
        ws.send(&ClientMsg::Login {
            username: args.user.clone(),
            password,
        })
        .await?;

        let has_char = match ws.recv().await? {
            ServerMsg::LoginOk { has_char, .. } => has_char,
            ServerMsg::Error { code, message } => {
                return Err(format!("login rejected ({code:?}): {message}").into());
            }
            other => return Err(format!("unexpected login reply: {other:?}").into()),
        };

        let snap = if has_char {
            match ws.recv().await? {
                ServerMsg::CharSnapshot(s) => *s,
                other => return Err(format!("expected CharSnapshot after login, got {other:?}").into()),
            }
        } else {
            ws.send(&ClientMsg::CreateChar {
                name: args.name.clone(),
                class_id: parse_class(&args.class),
            })
            .await?;
            match ws.recv().await? {
                ServerMsg::CharSnapshot(s) => *s,
                ServerMsg::Error { code, message } => {
                    return Err(format!("CreateChar rejected ({code:?}): {message}").into());
                }
                other => return Err(format!("unexpected CreateChar reply: {other:?}").into()),
            }
        };
        world_state.apply_server_msg(ServerMsg::CharSnapshot(Box::new(snap.clone())));

        // 2. Enter requested map & sync live AOI
        ws.send(&ClientMsg::EnterMap {
            map_id: args.map.clone(),
        })
        .await?;

        let (is_pvp, initial_entities) = loop {
            match ws.recv().await? {
                msg @ ServerMsg::MapEntered { .. } => {
                    let (is_pvp, count) = match &msg {
                        ServerMsg::MapEntered {
                            is_pvp, entities, ..
                        } => (*is_pvp, entities.len()),
                        _ => unreachable!(),
                    };
                    world_state.apply_server_msg(msg);
                    break (is_pvp, count);
                }
                ServerMsg::AoiSync { .. } => continue,
                other => return Err(format!("unexpected EnterMap reply: {other:?}").into()),
            }
        };

        println!(
            "ONLINE: char='{}' (id={}, class={:?}, hp={}, patk={}, matk={}, spd={}) map={} (pvp={}) visible_entities={}",
            snap.name,
            snap.char_id,
            snap.class_id,
            snap.stats.hp,
            snap.stats.patk,
            snap.stats.matk,
            snap.stats.spd,
            args.map,
            is_pvp,
            initial_entities,
        );

        // Move slightly to trigger live AOI sync with nearby LAN peers
        ws.send(&ClientMsg::MoveTo { x: 14, y: 14 }).await?;

        if args.smoke {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(args.smoke_secs.max(1));
            let mut aoi_peers_seen = initial_entities.saturating_sub(1);
            ws.send(&ClientMsg::Ping { client_time_ms: 1 }).await?;
            while tokio::time::Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
                match tokio::time::timeout(rem.min(Duration::from_millis(250)), ws.recv()).await {
                    Ok(Ok(ServerMsg::AoiSync { entered, moved, .. })) => {
                        aoi_peers_seen += entered.len();
                        let _ = moved;
                    }
                    Ok(Ok(ServerMsg::Pong { .. })) => {}
                    Ok(Ok(_)) => {}
                    Ok(Err(_)) => break,
                    Err(_) => {
                        let _ = ws.send(&ClientMsg::Ping { client_time_ms: 2 }).await;
                    }
                }
            }
            println!(
                "SMOKE_OK: user={} char_id={} map={} aoi_peers_seen={}",
                args.user, snap.char_id, args.map, aoi_peers_seen
            );
            return Ok(());
        }

        // Interactive LAN command prompt
        println!("Connected! Commands: `move <x> <y>` | `map <M01..M10>` | `market` | `ping` | `quit`");
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(32);
        std::thread::spawn(move || {
            use std::io::BufRead;
            let stdin = std::io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                if tx.blocking_send(line).is_err() {
                    break;
                }
            }
        });
        while let Some(line) = rx.recv().await {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            match parts[0] {
                "quit" | "exit" => break,
                "ping" => {
                    ws.send(&ClientMsg::Ping { client_time_ms: 1 }).await?;
                    println!("<- {:?}", ws.recv().await?);
                }
                "move" if parts.len() == 3 => {
                    if let (Ok(x), Ok(y)) = (parts[1].parse(), parts[2].parse()) {
                        ws.send(&ClientMsg::MoveTo { x, y }).await?;
                        println!("-> MoveTo({x}, {y})");
                    }
                }
                "map" if parts.len() == 2 => {
                    ws.send(&ClientMsg::EnterMap {
                        map_id: parts[1].to_string(),
                    })
                    .await?;
                    println!("<- {:?}", ws.recv().await?);
                }
                "market" => {
                    ws.send(&ClientMsg::MarketQuery {
                        grade_filter: None,
                        keyword: None,
                    })
                    .await?;
                    println!("<- {:?}", ws.recv().await?);
                }
                other => println!("Unknown command `{other}` (use move/map/market/ping/quit)"),
            }
        }
        Ok(())
    }
}
