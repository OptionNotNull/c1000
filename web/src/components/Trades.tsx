import { memo } from 'react'
import { cents, centsSigned, shares, tone, usd } from '../lib/format'
import type { Market } from '../lib/protocol'

const time = new Intl.DateTimeFormat('en-GB', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
})

/** Running trade tape for the focused market, newest first. */
export const Trades = memo(function Trades({ market }: { market: Market | null }) {
  const open = market?.stats.open ?? null
  const trades = market?.trades ?? []
  return (
    <aside className="trades" aria-label="Running trades">
      <div className="book-label">
        <span>TRADES</span>
        <span className="num dim">{market ? market.stats.trades : ''}</span>
      </div>
      <div className="trades-body">
        <table className="trades-table">
          <thead>
            <tr>
              <th>Time</th>
              <th>Side</th>
              <th>Price</th>
              <th>Action</th>
              <th>Shares</th>
              <th>Val</th>
            </tr>
          </thead>
          <tbody>
            {trades.length === 0 && (
              <tr className="waiting">
                <td colSpan={6}>No trades yet this round</td>
              </tr>
            )}
            {trades.map((t) => {
              const ref = open == null ? null : t.outcome === 'up' ? open : 1 - open
              const d = ref == null ? null : t.price - ref
              return (
                <tr key={t.id} className="trade-row">
                  <td className="dim">{time.format(t.ts)}</td>
                  <td className={`side-k ${t.outcome}`}>{t.outcome === 'up' ? 'UP' : 'DOWN'}</td>
                  <td className={tone(t.price, ref)}>
                    {cents(t.price)}
                    {d != null && <span className="t-chg"> ({centsSigned(d)})</span>}
                  </td>
                  <td className={t.side === 'buy' ? 'up' : 'down'}>
                    {t.side === 'buy' ? 'Buy' : 'Sell'}
                  </td>
                  <td className="t-sz">{shares(t.size)}</td>
                  <td>{usd(t.price * t.size)}</td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </aside>
  )
})
