import { COINS, type Coin, type Market, type Tf } from '../lib/protocol'
import { Panel } from './Panel'
import { Trades } from './Trades'

interface Props {
  markets: Record<Coin, Market | null>
  tf: Tf
  focus: Coin | null
  onFocus: (c: Coin) => void
}

export function Grid({ markets, tf, focus, onFocus }: Props) {
  const coins = focus ? [focus] : COINS
  return (
    <div className={`grid ${focus ? 'grid-focus' : ''}`}>
      {coins.map((c) => (
        <Panel
          key={`${tf}-${c}`}
          coin={c}
          tf={tf}
          market={markets[c]}
          focused={focus === c}
          onFocus={onFocus}
        />
      ))}
      {focus && <Trades market={markets[focus]} />}
    </div>
  )
}
