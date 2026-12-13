//! Bing+ Free Market query (legacy & indexed category/sub_category/price), listing (unique & stack),
//! full/partial buy, and cancel WS gateway handlers.

use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::market::{MarketQueryFilter, MarketService};
use crate::net::session::OutboundCommand;

use super::shield::now_unix_ms;
use super::GatewayState;

fn active_identity(state: &GatewayState, sid: Option<u64>) -> Option<(u64, u64)> {
    let (acc, cid) = sid.and_then(|id| state.sessions.get_session_identity(id))?;
    Some((acc, cid?))
}

fn active_char(state: &GatewayState, sid: Option<u64>) -> Option<u64> {
    active_identity(state, sid).map(|(_, cid)| cid)
}

fn lookup_listing_seller_account(state: &GatewayState, listing_id: u64) -> Option<u64> {
    state
        .db
        .with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT c.account_id FROM market_listings m \
                 JOIN characters c ON c.char_id = m.seller_char_id \
                 WHERE m.listing_id = ?1",
            )?;
            let mut rows = stmt.query(crate::db::params![listing_id as i64])?;
            if let Some(row) = rows.next()? {
                let acc: i64 = row.get(0)?;
                Ok(Some(acc as u64))
            } else {
                Ok(None)
            }
        })
        .ok()
        .flatten()
}

async fn send_err(out_tx: &mpsc::Sender<OutboundCommand>, code: GameErrorCode, msg: impl Into<String>) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error { code, message: msg.into() }))
        .await;
}

async fn send_trade_ok(
    state: &GatewayState,
    out_tx: &mpsc::Sender<OutboundCommand>,
    cid: u64,
    listing_id: u64,
    push_snapshot: bool,
) {
    let bal = state
        .db
        .get_character(cid as i64)
        .ok()
        .flatten()
        .map(|c| c.silver as u64)
        .unwrap_or(0);
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::MarketTradeOk { listing_id, silver_balance: bal }))
        .await;
    if push_snapshot {
        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
            &state.db,
            &state.data,
            cid,
            state.daily.current_day(),
        ) {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                .await;
        }
    }
}

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    client_kind: xian_shield_wire::ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::MarketQuery { grade_filter, keyword } => {
            match MarketService::query_listings(&state.db, &state.data, grade_filter, None, keyword.as_deref()) {
                Ok(listings) => {
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::MarketListings { listings })).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketQueryFiltered {
            category,
            sub_category,
            item_def_id,
            grade_filter,
            min_price,
            max_price,
            keyword,
        } => {
            let filter = MarketQueryFilter {
                category,
                sub_category,
                item_def_id: item_def_id.as_deref(),
                grade: grade_filter,
                min_price,
                max_price,
                keyword: keyword.as_deref(),
                pets_only: false,
            };
            match MarketService::query_listings_filtered(&state.db, &state.data, filter) {
                Ok(listings) => {
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::MarketListings { listings })).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketListItem { item_id, price_silver } => {
            let Some(cid) = active_char(state, active_session_id) else {
                return send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
            };
            match MarketService::list_item_by_id(&state.db, &state.data, cid, item_id, price_silver) {
                Ok(lid) => send_trade_ok(state, out_tx, cid, lid, false).await,
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketListStack { item_def_id, count, unit_price_silver } => {
            let Some(cid) = active_char(state, active_session_id) else {
                return send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
            };
            match MarketService::list_stack_by_unit_price(
                &state.db,
                &state.data,
                cid,
                &item_def_id,
                count,
                unit_price_silver,
            ) {
                Ok(lid) => send_trade_ok(state, out_tx, cid, lid, true).await,
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketBuy { listing_id } => {
            let Some((buyer_acc, cid)) = active_identity(state, active_session_id) else {
                return send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
            };
            let seller_acc = lookup_listing_seller_account(state, listing_id).unwrap_or(0);
            match MarketService::buy_listing(&state.db, &state.data, cid, listing_id) {
                Ok((_bal, seller_net, tax)) => {
                    let paid = seller_net.saturating_add(tax);
                    if seller_acc != 0 {
                        let _ = state.anticheat.record_market_trade(
                            buyer_acc,
                            cid,
                            seller_acc,
                            paid,
                            20_000,
                            now_unix_ms(),
                            state.shield.current_mode(),
                            client_kind,
                        );
                    }
                    send_trade_ok(state, out_tx, cid, listing_id, true).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketBuyQty { listing_id, qty } => {
            let Some((buyer_acc, cid)) = active_identity(state, active_session_id) else {
                return send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
            };
            let seller_acc = lookup_listing_seller_account(state, listing_id).unwrap_or(0);
            match MarketService::buy_listing_qty(&state.db, &state.data, cid, listing_id, qty) {
                Ok((_bal, seller_net, tax)) => {
                    let paid = seller_net.saturating_add(tax);
                    if seller_acc != 0 {
                        let _ = state.anticheat.record_market_trade(
                            buyer_acc,
                            cid,
                            seller_acc,
                            paid,
                            20_000,
                            now_unix_ms(),
                            state.shield.current_mode(),
                            client_kind,
                        );
                    }
                    send_trade_ok(state, out_tx, cid, listing_id, true).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        ClientMsg::MarketCancel { listing_id } => {
            let Some(cid) = active_char(state, active_session_id) else {
                return send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
            };
            match MarketService::cancel_listing(&state.db, cid, listing_id) {
                Ok(()) => send_trade_ok(state, out_tx, cid, listing_id, false).await,
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        _ => {}
    }
}
