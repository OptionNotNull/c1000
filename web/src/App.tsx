import { useCallback, useEffect, useState } from 'react'
import { Grid } from './components/Grid'
import { useMarketFeed, type FeedState } from './hooks/useMarketFeed'
import { COINS, isCoin, type Coin } from './lib/protocol'

function readHash(): Coin | null {
  const h = window.location.hash.replace('#', '').toLowerCase()
  return isCoin(h) ? h : null
}

function liveState(f: FeedState): { cls: string; label: string } {
  if (f.socket !== 'open') return { cls: 'down', label: 'Server disconnected' }
  if (f.upstream === 'connected') return { cls: 'ok', label: 'Upstream connected' }
  if (f.upstream === 'down') return { cls: 'down', label: 'Upstream down' }
  return { cls: 'warn', label: 'Connecting' }
}

export default function App() {
  const feed = useMarketFeed()
  const [focus, setFocusState] = useState<Coin | null>(readHash)

  const setFocus = useCallback((c: Coin | null) => {
    setFocusState(c)
    const url = c ? `#${c}` : window.location.pathname + window.location.search
    window.history.replaceState(null, '', url)
  }, [])

  useEffect(() => {
    const onHash = () => setFocusState(readHash())
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      if (e.key === 'Escape') setFocus(null)
      const n = Number(e.key)
      if (n >= 1 && n <= COINS.length) setFocus(COINS[n - 1])
    }
    window.addEventListener('hashchange', onHash)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('hashchange', onHash)
      window.removeEventListener('keydown', onKey)
    }
  }, [setFocus])

  // Keep keyboard focus on the visible panel after switching modes.
  useEffect(() => {
    const sel = focus ? '.panel.focused' : null
    if (sel) document.querySelector<HTMLElement>(sel)?.focus()
  }, [focus])

  const live = liveState(feed)
  return (
    <div className="app">
      <div className="topbar">
        <span className="title">Polymarket · Order Book</span>
        <span className={`live ${live.cls}`} title={live.label} aria-label={live.label} />
        {feed.mock && <span className="tag">mock</span>}
      </div>
      <main className="scroll">
        <Grid markets={feed.markets} focus={focus} onFocus={setFocus} />
      </main>
    </div>
  )
}
