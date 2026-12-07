//! Wire types sent to the web client (mirrored in web/src/lib/protocol.ts).
use serde::{Deserialize, Serialize};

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

/// Round length of a market series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tf {
    #[serde(rename = "5m")]
    #[default]
    M5,
    #[serde(rename = "15m")]
    M15,
}

impl Tf {
    pub const ALL: [Tf; 2] = [Tf::M5, Tf::M15];

    pub fn secs(self) -> u64 {
        match self {
            Tf::M5 => 300,
            Tf::M15 => 900,
        }
    }

    /// As used in Polymarket slugs (`btc-updown-15m-…`).
    pub fn label(self) -> &'static str {
        match self {
            Tf::M5 => "5m",
            Tf::M15 => "15m",
        }
    }

    /// Start of the round containing `now` (unix secs).
    pub fn round_start(self, now: u64) -> u64 {
        now - now % self.secs()
    }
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
    pub tf: Tf,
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
    Snapshot {
        markets: Vec<MarketMsg>,
    },
    Market {
        market: Box<MarketMsg>,
    },
    Status {
        upstream: Upstream,
        mock: bool,
    },
    Rounds {
        tf: Tf,
        from: u64,
        to: u64,
        rounds: Vec<RoundMsg>,
    },
    Replay {
        tf: Tf,
        state: ReplayState,
        start: Option<u64>,
        end: Option<u64>,
        playing: bool,
        speed: f64,
        error: Option<String>,
        buckets: Vec<Bucket>,
    },
    /// Current replay time, unix ms.
    Clock {
        t: u64,
    },
}

/// Per-coin summary of a historical round. `result` is only set when the round ended.
#[derive(Debug, Clone, Serialize)]
pub struct RoundCoinMsg {
    pub coin: String,
    pub open: Option<f64>,
    pub close: Option<f64>,
    pub result: Option<Outcome>,
    pub volume: f64,
    pub trades: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoundMsg {
    pub start: u64,
    pub end: u64,
    pub ended: bool,
    pub coins: Vec<RoundCoinMsg>,
}

/// Replay volume histogram bucket: `v` dollars, `up` = Up-side pressure won.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bucket {
    pub v: f64,
    pub up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayState {
    Idle,
    Loading,
    Ready,
    Error,
}

impl ServerMsg {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("serialize")
    }
}
