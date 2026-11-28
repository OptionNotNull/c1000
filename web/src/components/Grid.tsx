import { COINS, type Coin, type Market } from '../lib/protocol'
import { Panel } from './Panel'
import { Trades } from './Trades'

interface Props {
  markets: Record<Coin, Market | null>
  focus: Coin | null
  onFocus: (c: Coin) => void
}

export function Grid({ markets, focus, onFocus }: Props) {
  const coins = focus ? [focus] : COINS
  return (
    <div className={`grid ${focus ? 'grid-focus' : ''}`}>
      {coins.map((c) => (
        <Panel key={c} coin={c} market={markets[c]} focused={focus === c} onFocus={onFocus} />
      ))}
      {focus && <Trades market={markets[focus]} />}
    </div>
  )
}
