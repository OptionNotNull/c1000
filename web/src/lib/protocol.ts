// Types mirroring server/src/protocol.rs (server -> client messages).

export const COINS = ['btc', 'eth', 'sol', 'xrp'] as const
export type Coin = (typeof COINS)[number]

export interface Level {
  price: number // 0..1
  size: number // shares
}

export interface Book {
  bids: Level[] // best first (desc)
  asks: Level[] // best first (asc)
}

export interface MarketStats {
  open: number | null
  high: number | null
  low: number | null
  volume: number
  trades: number
}

export interface Trade {
  id: number // increasing within a round
  outcome: 'up' | 'down'
  side: 'buy' | 'sell' // taker side
  price: number // 0..1
  size: number // shares
  ts: number // unix ms
}

export interface Market {
  coin: Coin
  tf: Tf // round length
  title: string
  slug: string
  start: number // unix s
  end: number // unix s
  up: Book
  down: Book
  stats: MarketStats
  trades: Trade[] // newest first, max 60
}

export type Upstream = 'connected' | 'connecting' | 'down'

// ---- Replay (/replay socket) ----

export interface RoundCoin {
  coin: Coin
  open: number | null // first Up trade price
  close: number | null // last Up trade price
  result: 'up' | 'down' | null // null unless ended
  volume: number
  trades: number
}

export interface Round {
  start: number // unix s
  end: number // unix s
  ended: boolean
  coins: RoundCoin[]
}

export type ReplayPhase = 'idle' | 'loading' | 'ready' | 'error'

export interface VolumeBucket {
  v: number // $ volume of all coins' trades
  up: boolean // Up-side pressure >= Down-side
}

export interface ReplayInfo {
  tf: Tf
  state: ReplayPhase
  start: number | null
  end: number | null
  playing: boolean
  speed: number
  error: string | null
  buckets: VolumeBucket[] // 60 over [start, end)
}

export type ServerMessage =
  | { type: 'snapshot'; markets: Market[] }
  | { type: 'market'; market: Market }
  | { type: 'status'; upstream: Upstream; mock: boolean }
  | { type: 'rounds'; tf: Tf; from: number; to: number; rounds: Round[] } // newest first; echoes the request range
  | ({ type: 'replay' } & ReplayInfo)
  | { type: 'clock'; t: number } // unix ms

/** Client -> server commands on /replay. */
export type ReplayCommand =
  | { cmd: 'rounds'; tf: Tf; from: number; to: number } // starts in [from, to), unix s
  | { cmd: 'load'; tf: Tf; start: number }
  | { cmd: 'play' }
  | { cmd: 'pause' }
  | { cmd: 'seek'; t: number } // unix ms
  | { cmd: 'speed'; x: number }

export const SPEEDS = [0.5, 1, 2, 5, 10] as const

export const TFS = ['5m', '15m'] as const
export type Tf = (typeof TFS)[number]

/** Round length in seconds. */
export const TF_SECS: Record<Tf, number> = { '5m': 300, '15m': 900 }

export function isTf(v: unknown): v is Tf {
  return typeof v === 'string' && (TFS as readonly string[]).includes(v)
}

export function isCoin(v: unknown): v is Coin {
  return typeof v === 'string' && (COINS as readonly string[]).includes(v)
}
