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
  title: string
  slug: string
  start: number
  end: number
  up: Book
  down: Book
  stats: MarketStats
  trades: Trade[] // newest first, max 60
}

export type Upstream = 'connected' | 'connecting' | 'down'

export type ServerMessage =
  | { type: 'snapshot'; markets: Market[] }
  | { type: 'market'; market: Market }
  | { type: 'status'; upstream: Upstream; mock: boolean }

export function isCoin(v: unknown): v is Coin {
  return typeof v === 'string' && (COINS as readonly string[]).includes(v)
}
