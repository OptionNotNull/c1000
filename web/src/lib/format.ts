import type { Book, Level } from './protocol'

/** 0.52 -> "52", 0.525 -> "52.5" (decimals only when needed). */
export function cents(p: number | null | undefined): string {
  if (p == null || !Number.isFinite(p)) return '–'
  return String(Number((p * 100).toFixed(2)))
}

export function centsSigned(d: number): string {
  const s = cents(Math.abs(d))
  return d > 0 ? `+${s}` : d < 0 ? `-${s}` : '0'
}

export function usd(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return '–'
  const a = Math.abs(v)
  if (a >= 1e6) return `$${(v / 1e6).toFixed(2)}M`
  if (a >= 1e3) return `$${(v / 1e3).toFixed(1)}K`
  return `$${v.toFixed(0)}`
}

const shareFmtInt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })
const shareFmtDec = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 })
export function shares(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return ''
  return v >= 1000 ? shareFmtInt.format(v) : shareFmtDec.format(v)
}

export function int(v: number | null | undefined): string {
  return v == null ? '–' : shareFmtInt.format(v)
}

export function mmss(sec: number): string {
  const s = Math.max(0, Math.floor(sec))
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}

export function bestBid(b: Book | undefined): number | null {
  return b?.bids[0]?.price ?? null
}
export function bestAsk(b: Book | undefined): number | null {
  return b?.asks[0]?.price ?? null
}

export function mid(b: Book | undefined): number | null {
  const bid = bestBid(b)
  const ask = bestAsk(b)
  if (bid != null && ask != null) return (bid + ask) / 2
  return bid ?? ask
}

export function spread(b: Book | undefined): number | null {
  const bid = bestBid(b)
  const ask = bestAsk(b)
  return bid != null && ask != null ? ask - bid : null
}

export function total(levels: Level[]): number {
  let t = 0
  for (const l of levels) t += l.size
  return t
}

/** Bid share imbalance in [-1, 1]. */
export function imbalance(b: Book | undefined): number | null {
  if (!b) return null
  const bt = total(b.bids)
  const at = total(b.asks)
  return bt + at > 0 ? (bt - at) / (bt + at) : null
}

export type Tone = 'up' | 'down' | ''
export function tone(v: number | null, ref: number | null): Tone {
  if (v == null || ref == null) return ''
  const d = Math.round((v - ref) * 1e6)
  return d > 0 ? 'up' : d < 0 ? 'down' : ''
}
