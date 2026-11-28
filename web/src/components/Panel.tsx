import { memo } from 'react'
import { cents, centsSigned, mid, tone } from '../lib/format'
import type { Coin, Market } from '../lib/protocol'
import { Book } from './Book'
import { Countdown, RoundProgress } from './Countdown'
import { Stats } from './Stats'

interface Props {
  coin: Coin
  market: Market | null
  focused: boolean
  onFocus: (c: Coin) => void
}

export const Panel = memo(function Panel({ coin, market, focused, onFocus }: Props) {
  const open = market?.stats.open ?? null
  const upMid = mid(market?.up)
  const t = tone(upMid, open)
  const diff = upMid != null && open != null ? upMid - open : null
  const pct = diff != null && open ? (diff / open) * 100 : null
  const levels = focused ? 15 : 6
  const loading = market == null

  return (
    <section
      className={`panel ${focused ? 'focused' : ''}`}
      tabIndex={0}
      aria-label={`${coin.toUpperCase()} 5m market`}
      title={market?.title}
      onClick={() => !focused && onFocus(coin)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !focused) onFocus(coin)
      }}
    >
      <header className="panel-head">
        <span className="sym">{coin.toUpperCase()}</span>
        <span className="tag">5m</span>
        <span className={`px-big num ${t}`}>{upMid == null ? '–' : `${cents(upMid)}¢`}</span>
        {diff != null && (
          <span className={`chg num ${t}`}>
            {diff > 0 ? '▲' : diff < 0 ? '▼' : '■'} {centsSigned(diff)} (
            {Math.abs(pct ?? 0).toFixed(1)}%)
          </span>
        )}
        <span className="spacer" />
        <Countdown end={market?.end} />
      </header>
      <RoundProgress start={market?.start} end={market?.end} />
      <Stats market={market} />
      <div className="books">
        <Book side="up" book={market?.up} ref0={open} levels={levels} loading={loading} />
        <Book
          side="down"
          book={market?.down}
          ref0={open == null ? null : 1 - open}
          levels={levels}
          loading={loading}
        />
      </div>
    </section>
  )
})
