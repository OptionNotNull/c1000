//! Offline mock feed with real 5- and 15-minute round timing.
use std::time::Duration;

use crate::book::{Book, COINS, Hub, MarketState, Side, now_secs};
use crate::protocol::{Outcome, TakerSide, Tf, Upstream};

/// Tiny xorshift PRNG (no extra deps).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

const NAMES: [&str; 4] = ["Bitcoin", "Ethereum", "Solana", "XRP"];

fn new_round(tf: Tf, start: u64) -> Vec<MarketState> {
    COINS
        .iter()
        .zip(NAMES)
        .map(|(c, n)| {
            let mut m = MarketState::new(c, tf, start);
            m.title = format!("{n} Up or Down - mock {} round {start}", tf.label());
            m.up_token = format!("mock-{c}-{}-up", tf.label());
            m.down_token = format!("mock-{c}-{}-down", tf.label());
            m
        })
        .collect()
}

/// Build a ladder around `mid_ticks` (integer cents).
fn fill(book: &mut Book, mid_ticks: i64, rng: &mut Rng) {
    let mut bids = Vec::new();
    let mut asks = Vec::new();
    for i in 0..20 {
        let b = mid_ticks - 1 - i;
        let a = mid_ticks + 1 + i;
        if (1..=99).contains(&b) {
            bids.push((b as f64 / 100.0, (rng.f() * 2000.0 + 10.0).round()));
        }
        if (1..=99).contains(&a) {
            asks.push((a as f64 / 100.0, (rng.f() * 2000.0 + 10.0).round()));
        }
    }
    book.set_snapshot(&bids, &asks);
}

pub async fn run(hub: Hub) {
    let mut rng = Rng(now_secs() | 1);
    let mut current = Tf::ALL.map(|tf| tf.round_start(now_secs()));
    for (tf, &start) in Tf::ALL.iter().zip(&current) {
        hub.install_round(new_round(*tf, start));
    }
    hub.set_status(Upstream::Connected);
    // Up mid in cents, per market in hub order.
    let mut mids = vec![50i64; Tf::ALL.len() * COINS.len()];
    let mut iv = tokio::time::interval(Duration::from_millis(250));
    loop {
        iv.tick().await;
        for (i, tf) in Tf::ALL.iter().enumerate() {
            let start = tf.round_start(now_secs());
            if start != current[i] {
                current[i] = start;
                hub.install_round(new_round(*tf, start));
            }
        }
        let mut st = hub.state.lock().unwrap();
        for (i, m) in st.markets.iter_mut().enumerate() {
            if m.stats.open.is_none() {
                mids[i] = 50; // fresh round
            }
            if rng.f() < 0.3 {
                mids[i] = (mids[i] + if rng.f() < 0.5 { -1 } else { 1 }).clamp(3, 97);
            }
            fill(&mut m.up, mids[i], &mut rng);
            fill(&mut m.down, 100 - mids[i], &mut rng);
            // jiggle a level so updates look incremental
            m.up.set_level(
                Side::Bid,
                (mids[i] - 1) as f64 / 100.0,
                rng.f() * 500.0 + 1.0,
            );
            m.update_mid_stats();
            if rng.f() < 0.4 {
                let (o, p) = if rng.f() < 0.5 {
                    (Outcome::Up, mids[i])
                } else {
                    (Outcome::Down, 100 - mids[i])
                };
                let side = if rng.f() < 0.55 {
                    TakerSide::Buy
                } else {
                    TakerSide::Sell
                };
                m.record_trade(
                    o,
                    side,
                    p as f64 / 100.0,
                    (rng.f() * 100.0).round() + 1.0,
                    now_secs() * 1000,
                );
            }
        }
    }
}
