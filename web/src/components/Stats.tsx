import { bestAsk, cents, imbalance, int, mid, spread, usd } from '../lib/format'
import type { Market } from '../lib/protocol'

export function Stats({ market }: { market: Market | null }) {
  const s = market?.stats
  const upMid = mid(market?.up)
  const sp = spread(market?.up)
  const imb = imbalance(market?.up)
  const ua = bestAsk(market?.up)
  const da = bestAsk(market?.down)
  const sum = ua != null && da != null ? ua + da : null

  const items: [string, string, string?][] = [
    ['Open', cents(s?.open)],
    ['Mid', cents(upMid)],
    ['Vol', s ? usd(s.volume) : '–'],
    ['High', cents(s?.high)],
    ['Spread', sp == null ? '–' : `${cents(sp)}¢`],
    ['Trades', int(s?.trades)],
    ['Low', cents(s?.low)],
    [
      'Imb.',
      imb == null ? '–' : `${imb > 0 ? '+' : ''}${(imb * 100).toFixed(0)}%`,
      imb == null || Math.abs(imb) < 0.005 ? '' : imb > 0 ? 'up' : 'down',
    ],
    ['Up+Dn', sum == null ? '–' : `${cents(sum)}¢`],
  ]
  return (
    <div className="stats">
      {items.map(([k, v, t]) => (
        <div className="stat" key={k}>
          <span className="stat-k">{k}</span>
          <span className={`stat-v num ${t ?? ''}`}>{v}</span>
        </div>
      ))}
    </div>
  )
}
