//! Upstream Polymarket CLOB market websocket.
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::Value;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::book::{Hub, Side, now_secs};
use crate::market_lookup;
use crate::protocol::{TakerSide, Tf, Upstream};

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
    match et.as_str() {
        "book" => {
            let Ok(b) = serde_json::from_value::<BookEv>(ev) else {
                return;
            };
            if let Some((m, o)) = st.market_for_token(&b.asset_id) {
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
                if let Some((m, o)) = st.market_for_token(&c.asset_id) {
                    let side = if c.side.eq_ignore_ascii_case("BUY") {
                        Side::Bid
                    } else {
                        Side::Ask
                    };
                    m.book_mut(o).set_level(side, num(&c.price), num(&c.size));
                    m.update_mid_stats();
                }
            }
        }
        "last_trade_price" => {
            let Ok(t) = serde_json::from_value::<TradeEv>(ev) else {
                return;
            };
            if let Some((m, o)) = st.market_for_token(&t.asset_id) {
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
                m.record_trade(o, side, num(&t.price), num(&t.size), ts);
            }
        }
        _ => {}
    }
}

/// Open the next round's connection this long before it starts...
const LEAD_SECS: u64 = 60;
/// ...and keep the old one this long after it ends, so rounds overlap with no gap.
const TAIL_SECS: u64 = 15;

/// Run one websocket session until `deadline` (unix secs) or error.
async fn session(hub: &Hub, tf: Tf, round: u64, tokens: &[String], deadline: u64) -> Result<()> {
    let (ws, _) = connect_async(WS_URL).await?;
    let (mut tx, mut rx) = ws.split();
    let sub = serde_json::json!({ "assets_ids": tokens, "type": "market" });
    tx.send(Message::Text(sub.to_string().into())).await?;
    if is_live(tf, round) {
        hub.set_status(Upstream::Connected);
    }
    tracing::info!(
        "{} round {round}: connected, subscribed {} tokens",
        tf.label(),
        tokens.len()
    );

    let mut ping = tokio::time::interval(Duration::from_secs(10));
    ping.tick().await;
    let wait = deadline.saturating_sub(now_secs());
    let end = tokio::time::sleep(Duration::from_secs(wait));
    tokio::pin!(end);
    let mut was_live = is_live(tf, round);
    loop {
        // Report "connected" once a pre-opened round goes live.
        if !was_live && is_live(tf, round) {
            was_live = true;
            hub.set_status(Upstream::Connected);
        }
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

/// True while `round` is the round currently being shown.
fn is_live(tf: Tf, round: u64) -> bool {
    tf.round_start(now_secs()) == round
}

/// Keep one round's connection up (reconnecting on errors) until round end + TAIL_SECS.
async fn round_task(hub: Hub, tf: Tf, round: u64, tokens: Vec<String>) {
    let deadline = round + tf.secs() + TAIL_SECS;
    let mut backoff = Duration::from_secs(1);
    while now_secs() < deadline {
        match session(&hub, tf, round, &tokens, deadline).await {
            Ok(()) => break,
            Err(e) => {
                tracing::warn!(
                    "{} round {round}: upstream error: {e:#}; reconnecting in {backoff:?}",
                    tf.label()
                );
                if is_live(tf, round) {
                    hub.set_status(Upstream::Down);
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(10));
            }
        }
    }
    tracing::info!("{} round {round}: closed", tf.label());
}

/// Each round gets its own connection, opened LEAD_SECS before it starts and closed
/// TAIL_SECS after it ends. The next round's books fill in the background and go live
/// (already populated) exactly at the round boundary.
pub async fn run(hub: Hub) {
    hub.set_status(Upstream::Connecting);
    let loops: Vec<_> = Tf::ALL
        .iter()
        .map(|&tf| tokio::spawn(run_tf(hub.clone(), tf)))
        .collect();
    futures_util::future::join_all(loops).await;
}

/// The round loop for one timeframe (5m and 15m run side by side).
async fn run_tf(hub: Hub, tf: Tf) {
    let http = market_lookup::client();
    let mut tasks = tokio::task::JoinSet::new();
    let mut next = tf.round_start(now_secs());
    loop {
        // Skip rounds that are already over (e.g. after a long lookup outage).
        if next + tf.secs() <= now_secs() {
            next = tf.round_start(now_secs());
        }
        match market_lookup::lookup_round(&http, tf, next).await {
            Ok(markets) => {
                tracing::info!(
                    "{} round {next}: {}",
                    tf.label(),
                    markets
                        .iter()
                        .map(|m| m.title.as_str())
                        .collect::<Vec<_>>()
                        .join(" | ")
                );
                let tokens = markets
                    .iter()
                    .flat_map(|m| [m.up_token.clone(), m.down_token.clone()])
                    .collect();
                hub.stage_round(markets);
                tasks.spawn(round_task(hub.clone(), tf, next, tokens));
            }
            Err(e) => {
                tracing::error!(
                    "{} round {next}: lookup failed, skipping: {e:#}",
                    tf.label()
                );
                if is_live(tf, next) {
                    hub.set_status(Upstream::Down);
                }
            }
        }
        while tasks.try_join_next().is_some() {}
        next += tf.secs();
        let wake = next.saturating_sub(LEAD_SECS);
        tokio::time::sleep(Duration::from_secs(wake.saturating_sub(now_secs()))).await;
    }
}
