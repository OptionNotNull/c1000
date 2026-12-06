//! Gamma API lookup of the current 5- and 15-minute Up/Down markets.
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

use crate::book::{COINS, MarketState, now_secs};
use crate::protocol::Tf;

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

#[derive(Deserialize)]
struct Event {
    title: String,
    markets: Vec<GMarket>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GMarket {
    clob_token_ids: String,
    outcomes: String,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(UA)
        .timeout(Duration::from_secs(10))
        .build()
        .expect("http client")
}

async fn lookup_one(http: &reqwest::Client, coin: &str, tf: Tf, start: u64) -> Result<MarketState> {
    let mut m = MarketState::new(coin, tf, start);
    let url = format!("https://gamma-api.polymarket.com/events?slug={}", m.slug);
    let events: Vec<Event> = http
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let ev = events
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no event for {}", m.slug))?;
    let gm = ev.markets.first().context("event has no markets")?;
    let ids: Vec<String> = serde_json::from_str(&gm.clob_token_ids)?;
    let outcomes: Vec<String> = serde_json::from_str(&gm.outcomes)?;
    for (id, o) in ids.into_iter().zip(outcomes) {
        match o.to_ascii_lowercase().as_str() {
            "up" => m.up_token = id,
            "down" => m.down_token = id,
            other => return Err(anyhow!("unexpected outcome {other}")),
        }
    }
    if m.up_token.is_empty() || m.down_token.is_empty() {
        return Err(anyhow!("missing token ids for {}", m.slug));
    }
    m.title = ev.title;
    Ok(m)
}

/// Look up all 4 coins for the round starting at `start`, retrying with backoff
/// (the next round's market may not exist yet right at the boundary).
pub async fn lookup_round(http: &reqwest::Client, tf: Tf, start: u64) -> Result<Vec<MarketState>> {
    let mut delay = Duration::from_millis(500);
    loop {
        let results =
            futures_util::future::join_all(COINS.iter().map(|c| lookup_one(http, c, tf, start)))
                .await;
        let mut out = Vec::new();
        let mut err = None;
        for r in results {
            match r {
                Ok(m) => out.push(m),
                Err(e) => err = Some(e),
            }
        }
        match err {
            None => return Ok(out),
            Some(e) => {
                if now_secs() >= start + tf.secs() {
                    return Err(e.context("round ended before lookup succeeded"));
                }
                tracing::warn!(
                    "lookup {} round {start} failed: {e:#}; retry in {delay:?}",
                    tf.label()
                );
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(10));
            }
        }
    }
}
