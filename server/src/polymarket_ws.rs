//! Upstream Polymarket CLOB market websocket.
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::Value;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::book::{Hub, ROUND_SECS, Side, now_secs, round_start};
use crate::market_lookup;
use crate::protocol::{Outcome, TakerSide, Upstream};

const WS_URL: &str = "wss://ws-subscriptions-clob.polymarket.com/ws/market";

#[derive(Deserialize)]
struct RawLevel {
    price: String,
    size: String,
}

#[derive(Deserialize)]
struct BookEv {
    asset_id: String,
    #[serde(default)]
    bids: Vec<RawLevel>,
    #[serde(default)]
    asks: Vec<RawLevel>,
}

#[derive(Deserialize)]
struct PriceChange {
    asset_id: String,
    price: String,
    size: String,
    side: String,
}

#[derive(Deserialize)]
struct PriceChangeEv {
    price_changes: Vec<PriceChange>,
}

#[derive(Deserialize)]
struct TradeEv {
    asset_id: String,
    price: String,
    size: String,
    #[serde(default)]
    side: String,
    #[serde(default)]
    timestamp: Option<String>,
}

fn num(s: &str) -> f64 {
    s.parse().unwrap_or(0.0)
}

fn levels(v: &[RawLevel]) -> Vec<(f64, f64)> {
    v.iter().map(|l| (num(&l.price), num(&l.size))).collect()
}

/// Apply one upstream event to hub state. Unknown events are ignored.
pub fn apply_event(hub: &Hub, ev: Value) {
    let et = ev
        .get("event_type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut st = hub.state.lock().unwrap();
    let find = |markets: &mut Vec<crate::book::MarketState>, id: &str| {
        markets.iter_mut().enumerate().find_map(|(i, m)| {
            if m.up_token == id {
                Some((i, Outcome::Up))
            } else if m.down_token == id {
                Some((i, Outcome::Down))
            } else {
                None
            }
        })
    };
    match et.as_str() {
        "book" => {
            let Ok(b) = serde_json::from_value::<BookEv>(ev) else {
                return;
            };
            if let Some((i, o)) = find(&mut st.markets, &b.asset_id) {
                let m = &mut st.markets[i];
                m.book_mut(o)
                    .set_snapshot(&levels(&b.bids), &levels(&b.asks));
                m.update_mid_stats();
            }
        }
        "price_change" => {
            let Ok(pc) = serde_json::from_value::<PriceChangeEv>(ev) else {
                return;
            };
            for c in pc.price_changes {
                if let Some((i, o)) = find(&mut st.markets, &c.asset_id) {
                    let side = if c.side.eq_ignore_ascii_case("BUY") {
                        Side::Bid
                    } else {
                        Side::Ask
                    };
                    let m = &mut st.markets[i];
                    m.book_mut(o).set_level(side, num(&c.price), num(&c.size));
                    m.update_mid_stats();
                }
            }
        }
        "last_trade_price" => {
            let Ok(t) = serde_json::from_value::<TradeEv>(ev) else {
                return;
            };
            if let Some((i, o)) = find(&mut st.markets, &t.asset_id) {
                let ts = t
                    .timestamp
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or_else(|| now_secs() * 1000);
                let side = if t.side.eq_ignore_ascii_case("SELL") {
                    TakerSide::Sell
                } else {
                    TakerSide::Buy
                };
                st.markets[i].record_trade(o, side, num(&t.price), num(&t.size), ts);
            }
        }
        _ => {}
    }
}

/// Run one websocket session until `deadline` (unix secs) or error.
async fn session(hub: &Hub, tokens: Vec<String>, deadline: u64) -> Result<()> {
    let (ws, _) = connect_async(WS_URL).await?;
    let (mut tx, mut rx) = ws.split();
    let sub = serde_json::json!({ "assets_ids": tokens, "type": "market" });
    tx.send(Message::Text(sub.to_string().into())).await?;
    hub.set_status(Upstream::Connected);
    tracing::info!("upstream connected, subscribed {} tokens", tokens.len());

    let mut ping = tokio::time::interval(Duration::from_secs(10));
    ping.tick().await;
    let wait = deadline.saturating_sub(now_secs());
    let end = tokio::time::sleep(Duration::from_secs(wait));
    tokio::pin!(end);
    let mut logged = 0;
    loop {
        tokio::select! {
            _ = &mut end => return Ok(()),
            _ = ping.tick() => tx.send(Message::Text("PING".into())).await?,
            msg = tokio::time::timeout(Duration::from_secs(30), rx.next()) => {
                let msg = msg.map_err(|_| anyhow!("upstream idle timeout"))?;
                match msg {
                    None => return Err(anyhow!("upstream closed")),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(Message::Text(t))) => {
                        if t.as_str() == "PONG" { continue; }
                        if logged < 3 {
                            logged += 1;
                            tracing::debug!("raw: {}", &t.as_str()[..t.len().min(300)]);
                        }
                        match serde_json::from_str::<Value>(&t) {
                            Ok(Value::Array(a)) => a.into_iter().for_each(|e| apply_event(hub, e)),
                            Ok(v @ Value::Object(_)) => apply_event(hub, v),
                            Ok(_) => {}
                            Err(e) => tracing::debug!("non-json upstream msg: {e}"),
                        }
                    }
                    Some(Ok(Message::Close(_))) => return Err(anyhow!("upstream sent close")),
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

pub async fn run(hub: Hub) {
    let http = market_lookup::client();
    let mut backoff = Duration::from_secs(1);
    let mut current: Option<u64> = None;
    loop {
        let start = round_start(now_secs());
        if current != Some(start) {
            hub.set_status(Upstream::Connecting);
            match market_lookup::lookup_round(&http, start).await {
                Ok(markets) => {
                    tracing::info!(
                        "round {start}: {}",
                        markets
                            .iter()
                            .map(|m| m.title.as_str())
                            .collect::<Vec<_>>()
                            .join(" | ")
                    );
                    hub.install_round(markets);
                    current = Some(start);
                }
                Err(e) => {
                    tracing::error!("lookup failed: {e:#}");
                    hub.set_status(Upstream::Down);
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                    continue;
                }
            }
        }
        let tokens: Vec<String> = {
            let st = hub.state.lock().unwrap();
            st.markets
                .iter()
                .flat_map(|m| [m.up_token.clone(), m.down_token.clone()])
                .collect()
        };
        hub.set_status(Upstream::Connecting);
        match session(&hub, tokens, start + ROUND_SECS).await {
            Ok(()) => {
                backoff = Duration::from_secs(1);
                tracing::info!("round {start} ended, rolling over");
            }
            Err(e) => {
                tracing::warn!("upstream error: {e:#}; reconnecting in {backoff:?}");
                hub.set_status(Upstream::Down);
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}
