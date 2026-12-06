//! Order book + per-round market state, and the shared hub.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::protocol::*;

pub const COINS: [&str; 4] = ["btc", "eth", "sol", "xrp"];
pub const ROUND_SECS: u64 = 300;
pub const MAX_LEVELS: usize = 50;
/// Recent trades kept and sent per market.
pub const MAX_TRADES: usize = 60;
const SCALE: f64 = 10_000.0;

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn key(price: f64) -> u32 {
    (price * SCALE).round() as u32
}

#[derive(Debug, Default, Clone)]
pub struct Book {
    /// price key (price*10000) -> size
    pub bids: BTreeMap<u32, f64>,
    pub asks: BTreeMap<u32, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Bid,
    Ask,
}

impl Book {
    pub fn set_snapshot(&mut self, bids: &[(f64, f64)], asks: &[(f64, f64)]) {
        self.bids.clear();
        self.asks.clear();
        for &(p, s) in bids {
            self.set_level(Side::Bid, p, s);
        }
        for &(p, s) in asks {
            self.set_level(Side::Ask, p, s);
        }
    }

    pub fn set_level(&mut self, side: Side, price: f64, size: f64) {
        let map = match side {
            Side::Bid => &mut self.bids,
            Side::Ask => &mut self.asks,
        };
        let k = key(price);
        if size <= 0.0 {
            map.remove(&k);
        } else {
            map.insert(k, size);
        }
    }

    #[cfg(test)]
    pub fn best_bid(&self) -> Option<f64> {
        self.bids.keys().next_back().map(|&k| k as f64 / SCALE)
    }

    #[cfg(test)]
    pub fn best_ask(&self) -> Option<f64> {
        self.asks.keys().next().map(|&k| k as f64 / SCALE)
    }

    pub fn mid(&self) -> Option<f64> {
        let b = *self.bids.keys().next_back()? as f64;
        let a = *self.asks.keys().next()? as f64;
        Some(((a + b) / 2.0).round() / SCALE)
    }

    pub fn to_msg(&self) -> BookMsg {
        let lvl = |(&k, &s): (&u32, &f64)| Level {
            price: k as f64 / SCALE,
            size: s,
        };
        BookMsg {
            bids: self.bids.iter().rev().take(MAX_LEVELS).map(lvl).collect(),
            asks: self.asks.iter().take(MAX_LEVELS).map(lvl).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarketState {
    pub coin: String,
    pub tf: Tf,
    pub title: String,
    pub slug: String,
    pub start: u64,
    pub up_token: String,
    pub down_token: String,
    pub up: Book,
    pub down: Book,
    pub stats: Stats,
    pub trades: std::collections::VecDeque<Trade>,
    pub trade_seq: u64,
    pub dirty: bool,
}

impl MarketState {
    pub fn new(coin: &str, tf: Tf, start: u64) -> Self {
        Self {
            coin: coin.to_string(),
            tf,
            title: String::new(),
            slug: format!("{coin}-updown-{}-{start}", tf.label()),
            start,
            up_token: String::new(),
            down_token: String::new(),
            up: Book::default(),
            down: Book::default(),
            stats: Stats::default(),
            trades: Default::default(),
            trade_seq: 0,
            dirty: false,
        }
    }

    pub fn book_mut(&mut self, o: Outcome) -> &mut Book {
        match o {
            Outcome::Up => &mut self.up,
            Outcome::Down => &mut self.down,
        }
    }

    /// Update open/high/low from current Up mid. Call after any book change.
    pub fn update_mid_stats(&mut self) {
        if let Some(m) = self.up.mid() {
            let s = &mut self.stats;
            s.open.get_or_insert(m);
            s.high = Some(s.high.map_or(m, |h| h.max(m)));
            s.low = Some(s.low.map_or(m, |l| l.min(m)));
        }
        self.dirty = true;
    }

    /// Start the round's stats fresh (books are kept), e.g. when a pre-filled round goes live.
    pub fn reset_round_stats(&mut self) {
        self.stats = Stats::default();
        self.trades.clear();
        self.update_mid_stats();
    }

    /// `ts_ms` is unix milliseconds.
    pub fn record_trade(
        &mut self,
        outcome: Outcome,
        side: TakerSide,
        price: f64,
        size: f64,
        ts_ms: u64,
    ) {
        self.stats.volume += price * size;
        self.stats.trades += 1;
        self.trade_seq += 1;
        self.trades.push_front(Trade {
            id: self.trade_seq,
            outcome,
            side,
            price,
            size,
            ts: ts_ms,
        });
        self.trades.truncate(MAX_TRADES);
        self.dirty = true;
    }

    pub fn to_msg(&self) -> MarketMsg {
        MarketMsg {
            coin: self.coin.clone(),
            tf: self.tf,
            title: self.title.clone(),
            slug: self.slug.clone(),
            start: self.start,
            end: self.start + self.tf.secs(),
            up: self.up.to_msg(),
            down: self.down.to_msg(),
            stats: self.stats.clone(),
            trades: self.trades.iter().cloned().collect(),
        }
    }
}

pub struct HubState {
    /// The round being shown to clients.
    pub markets: Vec<MarketState>,
    /// The upcoming round, already connected and filling (empty if none staged).
    pub next: Vec<MarketState>,
    pub upstream: Upstream,
}

impl HubState {
    /// Find the market (current or upcoming round) that owns `token`.
    pub fn market_for_token(&mut self, token: &str) -> Option<(&mut MarketState, Outcome)> {
        self.markets
            .iter_mut()
            .chain(self.next.iter_mut())
            .find_map(|m| {
                if m.up_token == token {
                    Some((m, Outcome::Up))
                } else if m.down_token == token {
                    Some((m, Outcome::Down))
                } else {
                    None
                }
            })
    }
}

/// Put each of `new` in place of the entry with the same coin and timeframe (or append it).
fn replace_same(list: &mut Vec<MarketState>, new: Vec<MarketState>) {
    for m in new {
        match list.iter_mut().find(|x| x.coin == m.coin && x.tf == m.tf) {
            Some(x) => *x = m,
            None => list.push(m),
        }
    }
}

/// Shared state + broadcast channel of serialized ServerMsg JSON.
#[derive(Clone)]
pub struct Hub {
    pub state: Arc<Mutex<HubState>>,
    pub tx: broadcast::Sender<String>,
    pub mock: bool,
}

impl Hub {
    pub fn new(mock: bool) -> Self {
        let now = now_secs();
        let (tx, _) = broadcast::channel(1024);
        Self {
            state: Arc::new(Mutex::new(HubState {
                markets: Tf::ALL
                    .iter()
                    .flat_map(|&tf| {
                        COINS
                            .iter()
                            .map(move |c| MarketState::new(c, tf, tf.round_start(now)))
                    })
                    .collect(),
                next: Vec::new(),
                upstream: Upstream::Connecting,
            })),
            tx,
            mock,
        }
    }

    pub fn snapshot_msg(&self) -> String {
        let st = self.state.lock().unwrap();
        ServerMsg::Snapshot {
            markets: st.markets.iter().map(|m| m.to_msg()).collect(),
        }
        .to_json()
    }

    pub fn status_msg(&self) -> String {
        let st = self.state.lock().unwrap();
        ServerMsg::Status {
            upstream: st.upstream,
            mock: self.mock,
        }
        .to_json()
    }

    pub fn set_status(&self, s: Upstream) {
        self.state.lock().unwrap().upstream = s;
        let _ = self.tx.send(self.status_msg());
    }

    /// Replace the markets with the same coin and timeframe (new round) and broadcast a snapshot.
    pub fn install_round(&self, markets: Vec<MarketState>) {
        {
            let mut st = self.state.lock().unwrap();
            replace_same(&mut st.markets, markets);
        }
        let _ = self.tx.send(self.snapshot_msg());
    }

    /// Stage the upcoming round so its books fill before it starts.
    /// If nothing is live yet for that round (startup), it goes live immediately.
    pub fn stage_round(&self, markets: Vec<MarketState>) {
        let start = markets.first().map_or(0, |m| m.start);
        if start <= now_secs() {
            self.install_round(markets);
        } else {
            replace_same(&mut self.state.lock().unwrap().next, markets);
        }
    }

    /// Promote staged markets whose start time is reached. Returns true if any were promoted.
    fn promote_due(&self) -> bool {
        {
            let mut st = self.state.lock().unwrap();
            let now = now_secs();
            if !st.next.iter().any(|m| m.start <= now) {
                return false;
            }
            let (mut due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut st.next)
                .into_iter()
                .partition(|m| m.start <= now);
            st.next = later;
            for m in &mut due {
                m.reset_round_stats();
                m.dirty = false;
            }
            replace_same(&mut st.markets, due);
        }
        let _ = self.tx.send(self.snapshot_msg());
        true
    }

    /// Every 100ms: emit `market` for dirty markets (coalesced throttle).
    pub async fn run_throttle(self) {
        let mut iv = tokio::time::interval(std::time::Duration::from_millis(100));
        loop {
            iv.tick().await;
            if self.promote_due() {
                tracing::info!("round went live with pre-filled books");
            }
            let msgs: Vec<String> = {
                let mut st = self.state.lock().unwrap();
                st.markets
                    .iter_mut()
                    .filter(|m| m.dirty)
                    .map(|m| {
                        m.dirty = false;
                        ServerMsg::Market {
                            market: Box::new(m.to_msg()),
                        }
                        .to_json()
                    })
                    .collect()
            };
            for m in msgs {
                let _ = self.tx.send(m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_sorted_and_truncated() {
        let mut b = Book::default();
        let bids: Vec<_> = (1..=100).map(|i| (i as f64 / 1000.0, 10.0)).collect();
        let asks: Vec<_> = (101..=200).map(|i| (i as f64 / 1000.0, 5.0)).collect();
        b.set_snapshot(&bids, &asks);
        let m = b.to_msg();
        assert_eq!(m.bids.len(), MAX_LEVELS);
        assert_eq!(m.asks.len(), MAX_LEVELS);
        assert_eq!(m.bids[0].price, 0.100);
        assert!(m.bids.windows(2).all(|w| w[0].price > w[1].price));
        assert_eq!(m.asks[0].price, 0.101);
        assert!(m.asks.windows(2).all(|w| w[0].price < w[1].price));
    }

    #[test]
    fn level_update_and_remove() {
        let mut b = Book::default();
        b.set_snapshot(&[(0.5, 100.0)], &[(0.52, 50.0)]);
        b.set_level(Side::Bid, 0.51, 20.0);
        assert_eq!(b.best_bid(), Some(0.51));
        b.set_level(Side::Bid, 0.51, 0.0);
        assert_eq!(b.best_bid(), Some(0.5));
        b.set_level(Side::Ask, 0.52, 75.0);
        assert_eq!(b.to_msg().asks[0].size, 75.0);
        assert_eq!(b.best_ask(), Some(0.52));
        assert_eq!(b.mid(), Some(0.51));
    }

    #[test]
    fn float_key_stability() {
        let mut b = Book::default();
        b.set_level(Side::Ask, 0.1 + 0.2, 1.0); // 0.30000000000000004
        b.set_level(Side::Ask, 0.3, 2.0);
        assert_eq!(b.asks.len(), 1);
        assert_eq!(b.to_msg().asks[0].price, 0.3);
    }

    #[test]
    fn stats_and_trades() {
        let mut m = MarketState::new("btc", Tf::M5, 0);
        m.up.set_snapshot(&[(0.48, 1.0)], &[(0.52, 1.0)]);
        m.update_mid_stats();
        m.up.set_level(Side::Bid, 0.56, 1.0);
        m.up.set_level(Side::Ask, 0.52, 0.0);
        m.up.set_level(Side::Ask, 0.58, 1.0);
        m.update_mid_stats();
        assert_eq!(m.stats.open, Some(0.5));
        assert_eq!(m.stats.high, Some(0.57));
        assert_eq!(m.stats.low, Some(0.5));
        m.record_trade(Outcome::Down, TakerSide::Buy, 0.4, 10.0, 1);
        assert_eq!(m.stats.trades, 1);
        assert!((m.stats.volume - 4.0).abs() < 1e-9);
    }

    #[test]
    fn staged_round_receives_events_and_promotes_with_fresh_stats() {
        let hub = Hub::new(false);
        let future = now_secs() + 120;
        let mut m = MarketState::new("btc", Tf::M5, future);
        m.up_token = "U".into();
        m.down_token = "D".into();
        hub.stage_round(vec![m]);
        {
            let mut st = hub.state.lock().unwrap();
            let (m, o) = st.market_for_token("U").expect("staged token found");
            assert_eq!(o, Outcome::Up);
            m.up.set_snapshot(&[(0.4, 10.0)], &[(0.42, 5.0)]);
            m.record_trade(Outcome::Up, TakerSide::Buy, 0.41, 1.0, 1);
            m.update_mid_stats();
        }
        assert!(!hub.promote_due(), "not due before start");
        hub.state.lock().unwrap().next[0].start = now_secs();
        assert!(hub.promote_due());
        let st = hub.state.lock().unwrap();
        assert!(st.next.is_empty());
        let m = &st.markets[0];
        assert_eq!(m.up.to_msg().bids.len(), 1, "book kept");
        assert_eq!(m.stats.trades, 0, "pre-start trades dropped");
        assert_eq!(m.stats.open, Some(0.41), "open = mid at go-live");
    }

    #[test]
    fn timeframes_promote_independently() {
        let hub = Hub::new(false);
        assert_eq!(
            hub.state.lock().unwrap().markets.len(),
            8,
            "4 coins x 2 timeframes"
        );
        let future = now_secs() + 120;
        hub.stage_round(vec![MarketState::new("eth", Tf::M15, future)]);
        hub.state.lock().unwrap().next[0].start = now_secs();
        assert!(hub.promote_due());
        let st = hub.state.lock().unwrap();
        assert_eq!(st.markets.len(), 8);
        let eth: Vec<_> = st.markets.iter().filter(|m| m.coin == "eth").collect();
        assert_eq!(eth.len(), 2);
        let m15 = eth.iter().find(|m| m.tf == Tf::M15).unwrap();
        assert!(m15.slug.starts_with("eth-updown-15m-"));
        assert_eq!(m15.to_msg().end - m15.start, 900);
        let m5 = eth.iter().find(|m| m.tf == Tf::M5).unwrap();
        assert_eq!(m5.start % 300, 0, "5m market untouched");
    }
}
