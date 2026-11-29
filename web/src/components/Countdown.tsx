import { useClock } from '../lib/clock'
import { mmss } from '../lib/format'

function level(rem: number) {
  return rem <= 15 ? 'crit' : rem <= 60 ? 'warn' : ''
}

export function Countdown({ end }: { end: number | undefined }) {
  const now = useClock()
  if (end == null) return <span className="countdown">--:--</span>
  const rem = Math.max(0, end - now)
  return <span className={`countdown ${level(rem)}`}>{mmss(rem)}</span>
}

export function RoundProgress({ start, end }: { start?: number; end?: number }) {
  const now = useClock()
  if (start == null || end == null) return <div className="progress" />
  const rem = Math.max(0, end - now)
  const pct = Math.min(100, (rem / Math.max(1, end - start)) * 100)
  return (
    <div className="progress">
      <div className={`progress-fill ${level(rem)}`} style={{ width: `${pct}%` }} />
    </div>
  )
}
