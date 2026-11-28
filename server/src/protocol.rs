//! Wire types sent to the web client (mirrored in web/src/lib/protocol.ts).
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    pub price: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BookMsg {
    pub bids: Vec<Level>,
    pub asks: Vec<Level>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Stats {
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub volume: f64,
    pub trades: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TakerSide {
    Buy,
    Sell,
}

/// One executed trade. `ts` is unix **milliseconds**.
#[derive(Debug, Clone, Serialize)]
pub struct Trade {
    pub id: u64,
    pub outcome: Outcome,
    pub side: TakerSide,
    pub price: f64,
    pub size: f64,
    pub ts: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketMsg {
    pub coin: String,
    pub title: String,
    pub slug: String,
    pub start: u64,
    pub end: u64,
    pub up: BookMsg,
    pub down: BookMsg,
    pub stats: Stats,
    /// Most recent trades this round, newest first (max MAX_TRADES).
    pub trades: Vec<Trade>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Upstream {
    Connected,
    Connecting,
    Down,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ServerMsg {
    Snapshot { markets: Vec<MarketMsg> },
    Market { market: Box<MarketMsg> },
    Status { upstream: Upstream, mock: bool },
}

impl ServerMsg {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("serialize")
    }
}
