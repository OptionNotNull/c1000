//! `/replay` websocket: plays back a historical round (from purplefox, or a mock generator).
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use axum::extract::ws::{Message, WebSocket};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::book::{COINS, MAX_TRADES, now_secs};
use crate::protocol::*;
use crate::purplefox::{self, pb};

const NAMES: [&str; 4] = ["Bitcoin", "Ethereum", "Solana", "XRP"];
const TICK_MS: u64 = 100;
const BUCKETS: usize = 60;
const CACHE: usize = 3;
/// purplefox treats a round as final this long after its end.
const SETTLE_SECS: u64 = 15;

fn round4(p: f64) -> f64 {
    (p * 10_000.0).round() / 10_000.0
}

// ---------------------------------------------------------------- round data

/// One Up-book frame (only stored when it differs from the previous one).
struct Frame {
    ts: u64,
    bids: Box<[Level]>,
    asks: Box<[Level]>,
}

#[derive(Default)]
struct CoinData {
    frames: Vec<Frame>,
    /// Prefix max/min of Up mid over frames[..=i].
    hi: Vec<Option<f64>>,
    lo: Vec<Option<f64>>,
    /// Index of the first frame with both sides; its mid is the open.
    open_idx: Option<usize>,
    trades: Vec<Trade>,
    /// cumvol[i] = $ volume of trades[..i].
    cumvol: Vec<f64>,
}

fn mid(bids: &[Level], asks: &[Level]) -> Option<f64> {
    Some(round4((bids.first()?.price + asks.first()?.price) / 2.0))
}

/// Down book from the Up book: down bid = 1 - up ask, same sizes.
fn mirror(up: &BookMsg) -> BookMsg {
    let flip = |l: &Level| Level {
        price: round4(1.0 - l.price),
        size: l.size,
    };
    BookMsg {
        bids: up.asks.iter().map(flip).collect(),
        asks: up.bids.iter().map(flip).collect(),
    }
}

impl CoinData {
    fn finish(&mut self) {
        let (mut h, mut l): (Option<f64>, Option<f64>) = (None, None);
        for (i, f) in self.frames.iter().enumerate() {
            if let Some(m) = mid(&f.bids, &f.asks) {
                self.open_idx.get_or_insert(i);
                h = Some(h.map_or(m, |x| x.max(m)));
                l = Some(l.map_or(m, |x| x.min(m)));
            }
            self.hi.push(h);
            self.lo.push(l);
        }
        self.cumvol.push(0.0);
        let mut v = 0.0;
        for (i, t) in self.trades.iter_mut().enumerate() {
            t.id = i as u64 + 1;
            v += t.price * t.size;
            self.cumvol.push(v);
        }
    }

    /// (frame index, trade count) at time t.
    fn pos(&self, t: u64) -> (Option<usize>, usize) {
        (
            self.frames.partition_point(|f| f.ts <= t).checked_sub(1),
            self.trades.partition_point(|x| x.ts <= t),
        )
    }

    fn stats(&self, (fi, ti): (Option<usize>, usize)) -> Stats {
        let open = match (fi, self.open_idx) {
            (Some(fi), Some(oi)) if oi <= fi => mid(&self.frames[oi].bids, &self.frames[oi].asks),
            _ => None,
        };
        Stats {
            open,
            high: fi.and_then(|i| self.hi[i]),
            low: fi.and_then(|i| self.lo[i]),
            volume: self.cumvol[ti],
            trades: ti as u64,
        }
    }
}

pub struct RoundData {
    tf: Tf,
    start: u64,
    end: u64,
    coins: Vec<CoinData>,
    buckets: Vec<Bucket>,
}

impl RoundData {
    /// Build from purplefox-shaped frames (Up book) and trades (both outcomes).
    fn build(tf: Tf, start: u64, frames: Vec<pb::Frame>, trades: Vec<pb::Trade>) -> Self {
        let end = start + tf.secs();
        let mut coins: Vec<CoinData> = COINS.iter().map(|_| CoinData::default()).collect();
        let lv = |v: Vec<pb::Level>| -> Box<[Level]> {
            v.into_iter()
                .map(|l| Level {
                    price: l.price,
                    size: l.size,
                })
                .collect()
        };
        for f in frames {
            let Some(ci) = COINS.iter().position(|c| *c == f.coin) else {
                continue;
            };
            let (bids, asks) = (lv(f.bids), lv(f.asks));
            let cd = &mut coins[ci];
            if cd
                .frames
                .last()
                .is_some_and(|p| p.bids == bids && p.asks == asks)
            {
                continue;
            }
            cd.frames.push(Frame {
                ts: f.ts.max(0) as u64,
                bids,
                asks,
            });
        }
        let mut bv = [(0.0f64, 0.0f64); BUCKETS];
        let span = (end - start) * 1000;
        for t in trades {
            let Some(ci) = COINS.iter().position(|c| *c == t.coin) else {
                continue;
            };
            let outcome = match t.outcome.as_str() {
                "up" => Outcome::Up,
                "down" => Outcome::Down,
                _ => continue,
            };
            let side = if t.side == "sell" {
                TakerSide::Sell
            } else {
                TakerSide::Buy
            };
            let ts = t.ts.max(0) as u64;
            let rel = ts.wrapping_sub(start * 1000);
            if rel < span {
                let b = &mut bv[(rel * BUCKETS as u64 / span) as usize];
                let usd = t.price * t.size;
                if (outcome == Outcome::Up) == (side == TakerSide::Buy) {
                    b.0 += usd;
                } else {
                    b.1 += usd;
                }
            }
            coins[ci].trades.push(Trade {
                id: 0,
                outcome,
                side,
                price: t.price,
                size: t.size,
                ts,
            });
        }
        for c in &mut coins {
            c.frames.sort_by_key(|f| f.ts);
            c.trades.sort_by_key(|t| t.ts);
            c.finish();
        }
        let buckets = bv
            .iter()
            .map(|&(u, d)| Bucket {
                v: (u + d).round(),
                up: u >= d,
            })
            .collect();
        Self {
            tf,
            start,
            end,
            coins,
            buckets,
        }
    }

    fn market(&self, ci: usize, pos: (Option<usize>, usize)) -> MarketMsg {
        let c = &self.coins[ci];
        let up = pos
            .0
            .map(|i| BookMsg {
                bids: c.frames[i].bids.to_vec(),
                asks: c.frames[i].asks.to_vec(),
            })
            .unwrap_or_default();
        MarketMsg {
            coin: COINS[ci].into(),
            tf: self.tf,
            title: format!("{} Up or Down", NAMES[ci]),
            slug: format!("{}-updown-{}-{}", COINS[ci], self.tf.label(), self.start),
            start: self.start,
            end: self.end,
            down: mirror(&up),
            up,
            stats: c.stats(pos),
            trades: c.trades[..pos.1]
                .iter()
                .rev()
                .take(MAX_TRADES)
                .cloned()
                .collect(),
        }
    }
}

// ---------------------------------------------------------------- sources

pub struct Replay {
    mock: bool,
    /// One purplefox per timeframe, indexed like `Tf::ALL` (each stack records one round length).
    pf: [purplefox::Client; 2],
    configured: [bool; 2],
    cache: Mutex<VecDeque<Arc<RoundData>>>,
}

impl Replay {
    pub fn new(mock: bool, cfg: [purplefox::Config; 2]) -> Arc<Self> {
        Arc::new(Self {
            mock,
            configured: [cfg[0].url.is_some(), cfg[1].url.is_some()],
            pf: cfg.map(purplefox::Client::new),
            cache: Mutex::new(VecDeque::new()),
        })
    }

    fn client(&self, tf: Tf) -> Result<&purplefox::Client> {
        let i = tf_index(tf);
        anyhow::ensure!(
            self.configured[i],
            "no purplefox configured for {} replays",
            tf.label()
        );
        Ok(&self.pf[i])
    }

    async fn rounds(&self, tf: Tf, from: u64, to: u64) -> Result<Vec<RoundMsg>> {
        if self.mock {
            return Ok(mock_rounds(tf, from, to, now_secs()));
        }
        let mut v: Vec<RoundMsg> = self
            .client(tf)?
            .rounds(from, to)
            .await?
            .into_iter()
            .map(round_msg)
            .filter(|r| r.start >= from && r.start < to)
            .collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.start));
        Ok(v)
    }

    async fn load(&self, tf: Tf, start: u64) -> Result<Arc<RoundData>> {
        {
            let mut c = self.cache.lock().unwrap();
            if let Some(i) = c.iter().position(|r| r.tf == tf && r.start == start) {
                let r = c.remove(i).unwrap();
                c.push_front(r.clone());
                return Ok(r);
            }
        }
        let t0 = std::time::Instant::now();
        let (frames, trades) = if self.mock {
            mock_round(tf, start, true)
        } else {
            self.client(tf)?.replay(start).await?
        };
        let (nf, nt) = (frames.len(), trades.len());
        let data = Arc::new(RoundData::build(tf, start, frames, trades));
        tracing::info!(
            "replay {} round {start}: {nf} frames, {nt} trades, kept {} frames in {:?}",
            tf.label(),
            data.coins.iter().map(|c| c.frames.len()).sum::<usize>(),
            t0.elapsed()
        );
        let mut c = self.cache.lock().unwrap();
        c.retain(|r| !(r.tf == tf && r.start == start));
        c.push_front(data.clone());
        c.truncate(CACHE);
        Ok(data)
    }
}

fn tf_index(tf: Tf) -> usize {
    Tf::ALL.iter().position(|&x| x == tf).unwrap_or(0)
}

fn round_msg(r: pb::Round) -> RoundMsg {
    let ended = r.ended;
    RoundMsg {
        start: r.round_start.max(0) as u64,
        end: r.round_end.max(0) as u64,
        ended,
        coins: r
            .coins
            .into_iter()
            .map(|c| RoundCoinMsg {
                coin: c.coin,
                open: c.up_open,
                close: c.up_close,
                result: match c.result.as_deref() {
                    Some("up") if ended => Some(Outcome::Up),
                    Some("down") if ended => Some(Outcome::Down),
                    _ => None,
                },
                volume: c.volume,
                trades: c.trades,
            })
            .collect(),
    }
}

// ---------------------------------------------------------------- mock

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        r.next();
        r
    }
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

/// Deterministic fake round. `full = false` skips book frames (summary only).
fn mock_round(tf: Tf, start: u64, full: bool) -> (Vec<pb::Frame>, Vec<pb::Trade>) {
    let mut frames = Vec::new();
    let mut trades = Vec::new();
    for (ci, coin) in COINS.iter().enumerate() {
        let mut walk = Rng::new(start * 7 + ci as u64);
        let mut sizes = Rng::new(start * 13 + ci as u64);
        let mut tr = Rng::new(start * 17 + ci as u64);
        let mut m: i64 = 50;
        let steps = tf.secs() * 1000 / TICK_MS;
        for s in 0..steps {
            let ts = start * 1000 + s * TICK_MS;
            if walk.f() < 0.06 {
                let drift = if walk.f() < 0.5 { -1 } else { 1 };
                m = (m + drift).clamp(2, 98);
            }
            if full && (s == 0 || sizes.f() < 0.3) {
                let mut lvl = |p: i64| pb::Level {
                    price: p as f64 / 100.0,
                    size: (sizes.f() * 2000.0 + 10.0).round(),
                };
                frames.push(pb::Frame {
                    coin: coin.to_string(),
                    ts: ts as i64,
                    bids: (1..=12)
                        .map(|i| m - i)
                        .filter(|p| *p >= 1)
                        .map(&mut lvl)
                        .collect(),
                    asks: (1..=12)
                        .map(|i| m + i)
                        .filter(|p| *p <= 99)
                        .map(&mut lvl)
                        .collect(),
                });
            }
            if tr.f() < 0.08 {
                let up = tr.f() < 0.5;
                trades.push(pb::Trade {
                    coin: coin.to_string(),
                    outcome: if up { "up" } else { "down" }.into(),
                    side: if tr.f() < 0.55 { "buy" } else { "sell" }.into(),
                    price: if up { m } else { 100 - m } as f64 / 100.0,
                    size: (tr.f() * 100.0).round() + 1.0,
                    ts: ts as i64 + (tr.f() * TICK_MS as f64) as i64,
                    ..Default::default()
                });
            }
        }
    }
    // Same ordering purplefox uses.
    frames.sort_by(|a, b| (a.ts, &a.coin).cmp(&(b.ts, &b.coin)));
    trades.sort_by_key(|t| t.ts);
    (frames, trades)
}

fn mock_rounds(tf: Tf, from: u64, to: u64, now: u64) -> Vec<RoundMsg> {
    let len = tf.secs();
    let to = to.min(now + 1);
    let mut s = from.div_ceil(len) * len;
    let mut out = Vec::new();
    // Bound the work for silly ranges (one week of rounds).
    while s < to && out.len() < 2016 {
        let ended = s + len + SETTLE_SECS <= now;
        let (_, trades) = mock_round(tf, s, false);
        let coins = COINS
            .iter()
            .map(|c| {
                let mine: Vec<_> = trades.iter().filter(|t| t.coin == *c).collect();
                let ups: Vec<_> = mine.iter().filter(|t| t.outcome == "up").collect();
                let close = ups.last().map(|t| t.price);
                RoundCoinMsg {
                    coin: c.to_string(),
                    open: ups.first().map(|t| t.price),
                    close,
                    result: close
                        .filter(|_| ended)
                        .map(|p| if p >= 0.5 { Outcome::Up } else { Outcome::Down }),
                    volume: round4(mine.iter().map(|t| t.price * t.size).sum()),
                    trades: mine.len() as u64,
                }
            })
            .collect();
        out.push(RoundMsg {
            start: s,
            end: s + len,
            ended,
            coins,
        });
        s += len;
    }
    out.reverse();
    out
}

// ---------------------------------------------------------------- session

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Cmd {
    Rounds {
        from: u64,
        to: u64,
        #[serde(default)]
        tf: Tf,
    },
    Load {
        start: u64,
        #[serde(default)]
        tf: Tf,
    },
    Play,
    Pause,
    Seek {
        t: f64,
    },
    Speed {
        x: f64,
    },
}

enum Event {
    Rounds(Tf, u64, u64, Result<Vec<RoundMsg>>),
    Loaded(u64, Result<Arc<RoundData>>),
}

struct Session {
    /// Timeframe of the loaded (or loading) round.
    tf: Tf,
    state: ReplayState,
    start: Option<u64>,
    data: Option<Arc<RoundData>>,
    error: Option<String>,
    playing: bool,
    speed: f64,
    t: u64,
    /// Last sent (frame idx, trade count) per coin.
    last: Vec<(Option<usize>, usize)>,
    /// Bumped per load so stale results are ignored.
    gen_: u64,
}

impl Session {
    fn replay_msg(&self) -> ServerMsg {
        let d = self.data.as_ref();
        ServerMsg::Replay {
            tf: self.tf,
            state: self.state,
            start: self.start,
            end: self.start.map(|s| s + self.tf.secs()),
            playing: self.playing,
            speed: self.speed,
            error: self.error.clone(),
            buckets: d.map(|d| d.buckets.clone()).unwrap_or_default(),
        }
    }

    fn fail(&mut self, msg: impl Into<String>) -> ServerMsg {
        self.state = ReplayState::Error;
        self.error = Some(msg.into());
        self.playing = false;
        self.replay_msg()
    }

    fn snapshot(&mut self) -> Option<ServerMsg> {
        let d = self.data.as_ref()?;
        self.last = d.coins.iter().map(|c| c.pos(self.t)).collect();
        Some(ServerMsg::Snapshot {
            markets: (0..d.coins.len())
                .map(|i| d.market(i, self.last[i]))
                .collect(),
        })
    }

    /// Markets that changed since the last send.
    fn changed(&mut self) -> Vec<ServerMsg> {
        let Some(d) = self.data.as_ref() else {
            return vec![];
        };
        let mut out = vec![];
        for (i, c) in d.coins.iter().enumerate() {
            let p = c.pos(self.t);
            if self.last[i] != p {
                self.last[i] = p;
                out.push(ServerMsg::Market {
                    market: Box::new(d.market(i, p)),
                });
            }
        }
        out
    }

    fn clock(&self) -> ServerMsg {
        ServerMsg::Clock { t: self.t }
    }
}

async fn send(sock: &mut WebSocket, msgs: impl IntoIterator<Item = ServerMsg>) -> bool {
    for m in msgs {
        if sock.send(Message::Text(m.to_json().into())).await.is_err() {
            return false;
        }
    }
    true
}

pub async fn client(mut sock: WebSocket, rp: Arc<Replay>) {
    let mut s = Session {
        tf: Tf::M5,
        state: ReplayState::Idle,
        start: None,
        data: None,
        error: None,
        playing: false,
        speed: 1.0,
        t: 0,
        last: vec![],
        gen_: 0,
    };
    let upstream = if rp.mock || rp.configured.iter().any(|&c| c) {
        Upstream::Connected
    } else {
        Upstream::Down
    };
    let hello = [
        ServerMsg::Status {
            upstream,
            mock: rp.mock,
        },
        s.replay_msg(),
    ];
    if !send(&mut sock, hello).await {
        return;
    }
    let (tx, mut rx) = mpsc::unbounded_channel::<Event>();
    let mut iv = tokio::time::interval(Duration::from_millis(TICK_MS));
    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let out: Vec<ServerMsg> = tokio::select! {
            m = sock.recv() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(Message::Text(txt))) => match serde_json::from_str::<Cmd>(&txt) {
                    Ok(cmd) => handle(&mut s, cmd, &rp, &tx),
                    Err(_) => vec![s.fail("Bad command")],
                },
                _ => vec![],
            },
            Some(ev) = rx.recv() => match ev {
                Event::Rounds(tf, from, to, Ok(rounds)) => vec![ServerMsg::Rounds { tf, from, to, rounds }],
                Event::Rounds(_, _, _, Err(e)) => {
                    tracing::warn!("replay rounds: {e:#}");
                    vec![s.fail("Could not list rounds")]
                }
                Event::Loaded(g, _) if g != s.gen_ => vec![],
                Event::Loaded(_, Ok(d)) => {
                    s.t = d.start * 1000;
                    s.data = Some(d);
                    s.state = ReplayState::Ready;
                    s.error = None;
                    s.playing = false;
                    let snap = s.snapshot();
                    snap.into_iter().chain([s.replay_msg(), s.clock()]).collect()
                }
                Event::Loaded(_, Err(e)) => {
                    tracing::warn!("replay load: {e:#}");
                    vec![s.fail("Could not load round")]
                }
            },
            _ = iv.tick(), if s.playing => {
                let end = s.start.unwrap_or(0) * 1000 + s.tf.secs() * 1000;
                s.t = (s.t + (TICK_MS as f64 * s.speed).round() as u64).min(end);
                let mut out = s.changed();
                out.push(s.clock());
                if s.t >= end {
                    s.playing = false;
                    out.push(s.replay_msg());
                }
                out
            },
        };
        if !send(&mut sock, out).await {
            return;
        }
    }
}

fn handle(
    s: &mut Session,
    cmd: Cmd,
    rp: &Arc<Replay>,
    tx: &mpsc::UnboundedSender<Event>,
) -> Vec<ServerMsg> {
    let ready = s.state == ReplayState::Ready && s.data.is_some();
    match cmd {
        Cmd::Rounds { from, to, tf } => {
            let (rp, tx) = (rp.clone(), tx.clone());
            tokio::spawn(async move {
                let _ = tx.send(Event::Rounds(tf, from, to, rp.rounds(tf, from, to).await));
            });
            vec![]
        }
        Cmd::Load { start, tf } => {
            s.gen_ += 1;
            s.data = None;
            s.playing = false;
            s.tf = tf;
            s.start = Some(start);
            if start % tf.secs() != 0 {
                return vec![s.fail("Invalid round start")];
            }
            if start + tf.secs() + SETTLE_SECS > now_secs() {
                return vec![s.fail("Round still running")];
            }
            s.state = ReplayState::Loading;
            s.error = None;
            let (rp, tx, g) = (rp.clone(), tx.clone(), s.gen_);
            tokio::spawn(async move {
                let _ = tx.send(Event::Loaded(g, rp.load(tf, start).await));
            });
            vec![s.replay_msg()]
        }
        Cmd::Play if ready => {
            let mut out = vec![];
            let start = s.start.unwrap_or(0) * 1000;
            if s.t >= start + s.tf.secs() * 1000 {
                s.t = start;
                out.extend(s.snapshot());
                out.push(s.clock());
            }
            s.playing = true;
            out.push(s.replay_msg());
            out
        }
        Cmd::Pause if ready => {
            s.playing = false;
            vec![s.replay_msg(), s.clock()]
        }
        Cmd::Seek { t } if ready => {
            let start = s.start.unwrap_or(0) * 1000;
            let t = if t.is_finite() {
                t.max(0.0) as u64
            } else {
                start
            };
            s.t = t.clamp(start, start + s.tf.secs() * 1000);
            s.snapshot().into_iter().chain([s.clock()]).collect()
        }
        Cmd::Speed { x } => {
            s.speed = if x.is_finite() {
                x.clamp(0.25, 20.0)
            } else {
                1.0
            };
            vec![s.replay_msg()]
        }
        // play/pause/seek before a round is ready: nothing to do.
        _ => vec![],
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn lv(p: f64, s: f64) -> pb::Level {
        pb::Level { price: p, size: s }
    }

    fn frame(coin: &str, ts: i64, bid: Option<f64>, ask: Option<f64>) -> pb::Frame {
        pb::Frame {
            coin: coin.into(),
            ts,
            bids: bid.map(|p| lv(p, 10.0)).into_iter().collect(),
            asks: ask.map(|p| lv(p, 20.0)).into_iter().collect(),
        }
    }

    fn trade(coin: &str, outcome: &str, side: &str, price: f64, size: f64, ts: i64) -> pb::Trade {
        pb::Trade {
            coin: coin.into(),
            outcome: outcome.into(),
            side: side.into(),
            price,
            size,
            ts,
            ..Default::default()
        }
    }

    const S: u64 = 1_799_999_700;
    const MS: i64 = S as i64 * 1000;

    fn sample() -> RoundData {
        let frames = vec![
            frame("btc", MS, Some(0.40), None), // one-sided: no mid
            frame("btc", MS + 100, Some(0.48), Some(0.52)), // mid .50 = open
            frame("btc", MS + 200, Some(0.58), Some(0.62)), // .60
            frame("btc", MS + 300, Some(0.38), Some(0.42)), // .40
            frame("btc", MS + 400, Some(0.38), Some(0.42)), // duplicate, dropped
        ];
        let mut trades: Vec<_> = (0..70)
            .map(|i| trade("btc", "up", "buy", 0.5, 2.0, MS + 150 + i))
            .collect();
        trades.push(trade("eth", "down", "sell", 0.25, 4.0, MS + 10_000));
        RoundData::build(Tf::M5, S, frames, trades)
    }

    #[test]
    fn mirrors_down_from_up() {
        let up = BookMsg {
            bids: vec![
                Level {
                    price: 0.48,
                    size: 5.0,
                },
                Level {
                    price: 0.47,
                    size: 6.0,
                },
            ],
            asks: vec![Level {
                price: 0.52,
                size: 7.0,
            }],
        };
        let d = mirror(&up);
        assert_eq!(
            d.bids,
            vec![Level {
                price: 0.48,
                size: 7.0
            }]
        );
        assert_eq!(
            d.asks,
            vec![
                Level {
                    price: 0.52,
                    size: 5.0
                },
                Level {
                    price: 0.53,
                    size: 6.0
                }
            ]
        );
    }

    #[test]
    fn stats_at_time() {
        let d = sample();
        let btc = &d.coins[0];
        assert_eq!(btc.frames.len(), 4);
        let st = |t: u64| btc.stats(btc.pos(t));
        let s0 = st(S * 1000 + 50);
        assert_eq!((s0.open, s0.high, s0.low, s0.trades), (None, None, None, 0));
        let s1 = st(S * 1000 + 150);
        assert_eq!(
            (s1.open, s1.high, s1.low),
            (Some(0.5), Some(0.5), Some(0.5))
        );
        assert_eq!(s1.trades, 1);
        assert!((s1.volume - 1.0).abs() < 1e-9);
        let s3 = st(S * 1000 + 999);
        assert_eq!(
            (s3.open, s3.high, s3.low),
            (Some(0.5), Some(0.6), Some(0.4))
        );
        assert_eq!(s3.trades, 70);
        assert!((s3.volume - 70.0).abs() < 1e-9);

        let m = d.market(0, btc.pos(S * 1000 + 999));
        assert_eq!(m.trades.len(), MAX_TRADES);
        assert_eq!(m.trades[0].id, 70); // newest first, 1-based
        assert_eq!(m.trades[59].id, 11);
        assert_eq!(m.up.bids[0].price, 0.38);
        assert_eq!(m.down.bids[0].price, 0.58);
    }

    #[test]
    fn seek_index_lookup() {
        let d = sample();
        let btc = &d.coins[0];
        assert_eq!(btc.pos(S * 1000 - 1), (None, 0));
        assert_eq!(btc.pos(S * 1000), (Some(0), 0));
        assert_eq!(btc.pos(S * 1000 + 199), (Some(1), 50));
        assert_eq!(btc.pos(S * 1000 + 200), (Some(2), 51));
        assert_eq!(btc.pos(S * 1000 + 300_000), (Some(3), 70));
        // eth has no frames: empty book
        let m = d.market(1, d.coins[1].pos(S * 1000 + 20_000));
        assert!(m.up.bids.is_empty() && m.down.asks.is_empty());
        assert_eq!(m.stats.trades, 1);
    }

    #[test]
    fn buckets() {
        let d = sample();
        assert_eq!(d.buckets.len(), BUCKETS);
        // bucket 0: 70 up buys of $1
        assert_eq!(d.buckets[0], Bucket { v: 70.0, up: true });
        // bucket 2 (10s..15s): down sell of $1 counts as up pressure
        assert_eq!(d.buckets[2], Bucket { v: 1.0, up: true });
        assert_eq!(d.buckets[1], Bucket { v: 0.0, up: true });

        let d = RoundData::build(
            Tf::M5,
            S,
            vec![],
            vec![
                trade("sol", "down", "buy", 0.5, 4.0, MS + 299_999),
                trade("sol", "up", "buy", 0.5, 2.0, MS + 299_000),
                trade("sol", "up", "buy", 0.5, 2.0, MS + 300_000), // outside [start,end)
            ],
        );
        assert_eq!(d.buckets[59], Bucket { v: 3.0, up: false });
    }

    #[test]
    fn result_hidden_unless_ended() {
        let r = |ended| pb::Round {
            round_start: S as i64,
            round_end: S as i64 + 300,
            ended,
            coins: vec![pb::RoundCoin {
                coin: "btc".into(),
                result: Some("up".into()),
                up_open: Some(0.5),
                ..Default::default()
            }],
        };
        assert_eq!(round_msg(r(false)).coins[0].result, None);
        assert_eq!(round_msg(r(true)).coins[0].result, Some(Outcome::Up));
        let j = serde_json::to_string(&round_msg(r(true))).unwrap();
        assert!(j.contains(r#""result":"up""#), "{j}");
    }

    #[test]
    fn mock_is_deterministic() {
        let a = mock_round(Tf::M5, S, true);
        let b = mock_round(Tf::M5, S, true);
        assert_eq!(a.0.len(), b.0.len());
        assert_eq!(a.1.len(), b.1.len());
        let rs = mock_rounds(Tf::M5, S, S + 900, S + 600 + 20);
        assert_eq!(rs.len(), 3);
        assert_eq!(rs[0].start, S + 600);
        assert!(!rs[0].ended && rs[0].coins[0].result.is_none());
        assert!(rs[2].ended);
    }

    #[test]
    fn fifteen_minute_rounds() {
        let s15 = S - S % 900;
        let rs = mock_rounds(Tf::M15, s15, s15 + 2700, s15 + 2700 + 20);
        assert_eq!(rs.len(), 3);
        assert!(
            rs.iter()
                .all(|r| r.end - r.start == 900 && r.start % 900 == 0)
        );
        let (frames, trades) = mock_round(Tf::M15, s15, true);
        assert!(
            trades.iter().any(|t| t.ts as u64 >= (s15 + 600) * 1000),
            "trades span 15 minutes"
        );
        let d = RoundData::build(Tf::M15, s15, frames, trades);
        let m = d.market(0, d.coins[0].pos((s15 + 900) * 1000));
        assert_eq!(m.tf, Tf::M15);
        assert_eq!(m.end, s15 + 900);
        assert_eq!(m.slug, format!("btc-updown-15m-{s15}"));
    }
}
