//! Auth, session bootstrap & Grade A+ Market CLI command handlers.

use game_data::GameData;
use serde_json::json;
use shared_proto::{ClientMsg, GameErrorCode, MarketItemPayload, ServerMsg};

use crate::cli::*;
use crate::output::CliOutput;
use crate::transport::{CliWsClient, SavedSession};

use super::{connect_and_authenticate, recv_matching, resolve_server_and_session, run_char_mutation};

pub(super) async fn handle_auth(args: &CliArgs, action: &AuthAction) -> CliOutput {
    match action {
        AuthAction::Register { username, password } => {
            let cmd = "auth.register";
            let (server, _) = match resolve_server_and_session(args) {
                Ok(v) => v,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            let mut ws = match CliWsClient::connect(&server).await {
                Ok(w) => w,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            if let Err(e) = ws
                .send_msg(&ClientMsg::Register {
                    username: username.clone(),
                    password: password.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::LoginOk { .. })).await {
                Ok(v) => v,
                Err(o) => return o,
            };
            ws.close().await;
            match msg {
                ServerMsg::LoginOk {
                    session_token,
                    has_char,
                } => {
                    if let Some(sf) = &args.session_file {
                        let _ = SavedSession {
                            server,
                            token: session_token.clone(),
                            username: Some(username.clone()),
                            char_id: None,
                        }
                        .save(sf);
                    }
                    CliOutput::ok(
                        cmd,
                        json!({
                            "username": username,
                            "token": session_token,
                            "has_char": has_char
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        AuthAction::Login { username, password } => {
            let cmd = "auth.login";
            let (server, _) = match resolve_server_and_session(args) {
                Ok(v) => v,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            let mut ws = match CliWsClient::connect(&server).await {
                Ok(w) => w,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            if let Err(e) = ws
                .send_msg(&ClientMsg::Login {
                    username: username.clone(),
                    password: password.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::LoginOk { .. })).await {
                Ok(v) => v,
                Err(o) => return o,
            };
            let (token, has_char) = match msg {
                ServerMsg::LoginOk {
                    session_token,
                    has_char,
                } => (session_token, has_char),
                _ => unreachable!(),
            };
            let mut char_id = None;
            if has_char {
                if let Ok(ServerMsg::CharSnapshot(snap)) =
                    recv_matching(&mut ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
                {
                    char_id = Some(snap.char_id);
                }
            }
            ws.close().await;
            if let Some(sf) = &args.session_file {
                let _ = SavedSession {
                    server,
                    token: token.clone(),
                    username: Some(username.clone()),
                    char_id,
                }
                .save(sf);
            }
            CliOutput::ok(
                cmd,
                json!({
                    "username": username,
                    "token": token,
                    "has_char": has_char,
                    "char_id": char_id
                }),
            )
        }
        AuthAction::CreateChar { name, class } => {
            let cmd = "auth.create-char";
            let class_id = match parse_class_id(class) {
                Ok(c) => c,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::CreateChar {
                    name: name.clone(),
                    class_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg =
                match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_)))
                    .await
                {
                    Ok(v) => v,
                    Err(o) => return o,
                };
            conn.ws.close().await;
            match msg {
                ServerMsg::CharSnapshot(snap) => {
                    if let Some(sf) = &args.session_file {
                        if let Ok((server, saved)) = resolve_server_and_session(args) {
                            let _ = SavedSession {
                                server,
                                token: conn.token,
                                username: saved.and_then(|s| s.username),
                                char_id: Some(snap.char_id),
                            }
                            .save(sf);
                        }
                    }
                    CliOutput::ok(
                        cmd,
                        json!({
                            "char_id": snap.char_id,
                            "name": snap.name,
                            "class": format!("{:?}", snap.class_id),
                            "unlocked_skills": snap.unlocked_skills.len(),
                            "skill_points_total": snap.skill_points_total
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        AuthAction::Talents { alloc } => {
            let cmd = "auth.talents";
            let allocations = match parse_talent_allocs(alloc) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let data = GameData::load_embedded().unwrap();
            run_char_mutation(args, &data, cmd, ClientMsg::AllocateTalents { allocations }).await
        }
    }
}

pub(super) async fn handle_market(args: &CliArgs, action: &MarketAction) -> CliOutput {
    match action {
        MarketAction::Quote {
            category,
            grade,
            keyword,
        } => {
            let cmd = "market.quote";
            let grade_filter = match grade {
                Some(g) => match parse_grade(g) {
                    Ok(v) => Some(v),
                    Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
                },
                None => None,
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketQuery {
                    grade_filter,
                    keyword: keyword.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketListings { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketListings { listings } => {
                    let cat_filter = category.as_deref().map(|s| s.trim().to_lowercase());
                    let filtered: Vec<_> = listings
                        .into_iter()
                        .filter(|l| {
                            let Some(ref cf) = cat_filter else {
                                return true;
                            };
                            let lcat = match l.item {
                                MarketItemPayload::Equipment(_) => "equipment",
                                MarketItemPayload::Artifact(_) => "artifact",
                                MarketItemPayload::Pet(_) => "pet",
                                MarketItemPayload::Gem { .. } => "gem",
                                MarketItemPayload::SpiritAnchorJade { .. } => "jade",
                                MarketItemPayload::EnlightenmentStone { .. } => "enlightenment",
                                MarketItemPayload::Medicine { .. } => "medicine",
                                MarketItemPayload::Stack { .. } => {
                                    if l.category.is_empty() { "stack" } else { l.category.as_str() }
                                }
                            };
                            lcat == cf
                        })
                        .collect();
                    let mut prices: Vec<u64> = filtered.iter().map(|l| l.price_silver).collect();
                    prices.sort_unstable();
                    let min_p = prices.first().copied();
                    let max_p = prices.last().copied();
                    let median_p = if prices.is_empty() {
                        None
                    } else {
                        Some(prices[prices.len() / 2])
                    };
                    CliOutput::ok(
                        cmd,
                        json!({
                            "count": filtered.len(),
                            "min_price": min_p,
                            "median_price": median_p,
                            "max_price": max_p,
                            "listings": filtered.into_iter().map(|l| json!({
                                "listing_id": l.listing_id,
                                "seller_char_id": l.seller_char_id,
                                "seller_name": l.seller_name,
                                "grade": format!("{:?}", l.grade),
                                "price_silver": l.price_silver,
                                "item": l.item
                            })).collect::<Vec<_>>()
                        }),
                    )
                }
                _ => unreachable!(),
            }
        }
        MarketAction::List { item_id, price } => {
            let cmd = "market.list";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketListItem {
                    item_id: *item_id,
                    price_silver: *price,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
        MarketAction::ListStack { item_def_id, qty, price } => {
            super::items::handle_market_list_stack(args, item_def_id, *qty, *price).await
        }
        MarketAction::Buy { listing_id } => {
            let cmd = "market.buy";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketBuy {
                    listing_id: *listing_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
        MarketAction::Cancel { listing_id } => {
            let cmd = "market.cancel";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::MarketCancel {
                    listing_id: *listing_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::MarketTradeOk { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::MarketTradeOk {
                    listing_id,
                    silver_balance,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "listing_id": listing_id,
                        "silver_balance": silver_balance
                    }),
                ),
                _ => unreachable!(),
            }
        }
    }
}

