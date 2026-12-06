import { memo } from 'react'
import { cents, centsSigned, mid, tone } from '../lib/format'
import type { Coin, Market, Tf } from '../lib/protocol'
import { Book } from './Book'
import { Countdown, RoundProgress } from './Countdown'
import { Stats } from './Stats'

interface Props {
  coin: Coin
  tf: Tf
  market: Market | null
  focused: boolean
  onFocus: (c: Coin) => void
}

export const Panel = memo(function Panel({ coin, tf, market, focused, onFocus }: Props) {
  const open = market?.stats.open ?? null
  const upMid = mid(market?.up)
  const rowH = focused ? 26 : 22
  const loading = market == null

  return (
    <section
      className={`panel ${focused ? 'focused' : ''}`}
      tabIndex={0}
      aria-label={`${coin.toUpperCase()} ${tf} market`}
      onClick={() => !focused && onFocus(coin)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !focused) onFocus(coin)
      }}
    >
      <header className="panel-head">
        <span className="sym">{coin.toUpperCase()}</span>
        <span className={`tag ${tf === '15m' ? 'tag-15' : ''}`}>{tf}</span>
        <Side label="UP" cls="up" price={upMid} open={open} />
        <Side
          label="DOWN"
          cls="down"
          price={upMid == null ? null : 1 - upMid}
          open={open == null ? null : 1 - open}
        />
        <span className="spacer" />
        <Countdown end={market?.end} />
      </header>
      <RoundProgress start={market?.start} end={market?.end} />
      <Stats market={market} />
      <div className="books">
        <Book side="up" book={market?.up} ref0={open} rowH={rowH} loading={loading} />
        <Book
          side="down"
          book={market?.down}
          ref0={open == null ? null : 1 - open}
          rowH={rowH}
          loading={loading}
        />
      </div>
    </section>
  )
})

function Side(props: { label: string; cls: string; price: number | null; open: number | null }) {
  const { label, cls, price, open } = props
  const d = price != null && open != null ? price - open : null
  const t = tone(price, open)
  return (
    <span className="side">
      <span className={`side-k ${cls}`}>{label}</span>
      <span className="px-big num">{price == null ? '–' : `${cents(price)}¢`}</span>
      {d != null && (
        <span className={`chg num ${t}`}>
          {d > 0 ? '▲' : d < 0 ? '▼' : ''}
          {centsSigned(d)}
        </span>
      )}
    </span>
  )
}
