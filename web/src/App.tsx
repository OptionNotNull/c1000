import { useCallback, useEffect, useRef, useState } from 'react'
import { Drawer, type DrawerView } from './components/Drawer'
import { Grid } from './components/Grid'
import { Transport } from './components/Transport'
import { useMarketFeed, type FeedState } from './hooks/useMarketFeed'
import { useReplayFeed } from './hooks/useReplayFeed'
import { ClockContext } from './lib/clock'
import { COINS, SPEEDS, TFS, TF_SECS, isCoin, isTf, type Coin, type Tf } from './lib/protocol'

function readHash(): Coin | null {
  const h = window.location.hash.replace('#', '').toLowerCase()
  return isCoin(h) ? h : null
}

const TF_KEY = 'c1000.tf'

function readTf(): Tf {
  const v = localStorage.getItem(TF_KEY)
  return isTf(v) ? v : '5m'
}

function liveState(f: FeedState): { cls: string; label: string } {
  if (f.socket !== 'open') return { cls: 'down', label: 'Server disconnected' }
  if (f.upstream === 'connected') return { cls: 'ok', label: 'Upstream connected' }
  if (f.upstream === 'down') return { cls: 'down', label: 'Upstream down' }
  return { cls: 'warn', label: 'Connecting' }
}

const pillDate = new Intl.DateTimeFormat('en-GB', {
  weekday: 'short',
  day: 'numeric',
  month: 'short',
})

/** 1-based round number within its local day, and rounds in that day. */
function roundOfDay(start: number, secs: number): [number, number] {
  const d = new Date(start * 1000)
  d.setHours(0, 0, 0, 0)
  const from = d.getTime() / 1000
  d.setDate(d.getDate() + 1)
  return [Math.floor((start - from) / secs) + 1, Math.round((d.getTime() / 1000 - from) / secs)]
}

type Mode = 'live' | 'replay'

export default function App() {
  const feed = useMarketFeed()
  const [focus, setFocusState] = useState<Coin | null>(readHash)
  const [mode, setMode] = useState<Mode>('live')
  const [tf, setTfState] = useState<Tf>(readTf)
  const [drawer, setDrawer] = useState<DrawerView | null>(null)
  const [round, setRound] = useState<number | null>(null)
  const [roundTf, setRoundTf] = useState<Tf>('5m')
  const replayOn = mode === 'replay' || drawer === 'picker'
  const { state: rp, send } = useReplayFeed(replayOn)

  const setFocus = useCallback((c: Coin | null) => {
    setFocusState(c)
    const url = c ? `#${c}` : window.location.pathname + window.location.search
    window.history.replaceState(null, '', url)
  }, [])

  const setTf = useCallback((next: Tf) => {
    localStorage.setItem(TF_KEY, next)
    setTfState(next)
  }, [])
  const toggleTf = useCallback(() => setTf(tf === '5m' ? '15m' : '5m'), [setTf, tf])

  const load = useCallback(
    (start: number, rtf: Tf) => {
      setRound(start)
      setRoundTf(rtf)
      setMode('replay')
      setDrawer(null)
      send({ cmd: 'load', tf: rtf, start })
    },
    [send],
  )

  const goLive = useCallback(() => {
    setMode('live')
    setDrawer(null)
    setRound(null)
  }, [])

  // A fresh /replay socket is a fresh session: reload the round after a reconnect.
  // Seek/speed values sent but not yet echoed by the server.
  const pendingRef = useRef<{ t?: number; speed?: number }>({})
  useEffect(() => {
    pendingRef.current.t = undefined
  }, [rp.t])
  useEffect(() => {
    pendingRef.current.speed = undefined
  }, [rp.replay?.speed])
  const roundRef = useRef(round)
  roundRef.current = round
  const roundTfRef = useRef(roundTf)
  roundTfRef.current = roundTf
  const modeRef = useRef(mode)
  modeRef.current = mode
  useEffect(() => {
    if (rp.socket === 'open' && modeRef.current === 'replay' && roundRef.current != null)
      send({ cmd: 'load', tf: roundTfRef.current, start: roundRef.current })
  }, [rp.socket, send])

  const info = rp.replay
  const t = rp.t

  useEffect(() => {
    const onHash = () => setFocusState(readHash())
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      if (drawer) return // the drawer handles its own keys
      const k = e.key
      if (k === '[') {
        setDrawer('menu')
        e.preventDefault()
        return
      }
      if (k === 'Escape') setFocus(null)
      const n = Number(k)
      if (n >= 1 && n <= COINS.length) setFocus(COINS[n - 1])
      if (mode !== 'replay') {
        // Replay is 5m only, so the timeframe switch is live-only.
        if (k === 't' || k === 'T') {
          toggleTf()
          e.preventDefault()
        }
        return
      }

      const ready = info?.state === 'ready' && info.start != null && info.end != null
      const seek = (d: number) => {
        if (!ready || t == null) return
        // Build on the last value we sent, so fast repeats add up before the server echoes back.
        const base = pendingRef.current.t ?? t
        const to = Math.max(info.start! * 1000, Math.min(info.end! * 1000, base + d))
        pendingRef.current.t = to
        send({ cmd: 'seek', t: to })
      }
      const speedStep = (d: number) => {
        const cur = pendingRef.current.speed ?? info?.speed ?? 1
        const i = SPEEDS.indexOf(cur as (typeof SPEEDS)[number])
        const j = Math.max(0, Math.min(SPEEDS.length - 1, (i < 0 ? 1 : i) + d))
        pendingRef.current.speed = SPEEDS[j]
        send({ cmd: 'speed', x: SPEEDS[j] })
      }
      if (k === ' ') togglePlay()
      else if (k === 'ArrowLeft') seek(e.shiftKey ? -30_000 : -5_000)
      else if (k === 'ArrowRight') seek(e.shiftKey ? 30_000 : 5_000)
      else if (k === '-' || k === '_') speedStep(-1)
      else if (k === '=' || k === '+') speedStep(1)
      else if (k === ',' || k === '<') stepRound(-1)
      else if (k === '.' || k === '>') stepRound(1)
      else if (k === 'l' || k === 'L') goLive()
      else return
      e.preventDefault()
    }
    window.addEventListener('hashchange', onHash)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('hashchange', onHash)
      window.removeEventListener('keydown', onKey)
    }
  })

  function togglePlay() {
    if (info?.state !== 'ready' || info.end == null || info.start == null) return
    if (info.playing) send({ cmd: 'pause' })
    else {
      if (t != null && t >= info.end * 1000) send({ cmd: 'seek', t: info.start * 1000 })
      send({ cmd: 'play' })
    }
  }

  function stepRound(d: -1 | 1) {
    const base = info?.start ?? round
    const rtf = info?.tf ?? roundTf
    if (base != null) load(base + d * TF_SECS[rtf], rtf)
  }

  // Keep keyboard focus on the visible panel after switching modes.
  useEffect(() => {
    if (focus && !drawer) document.querySelector<HTMLElement>('.panel.focused')?.focus()
  }, [focus, drawer, tf])

  const replay = mode === 'replay'
  const shownTf: Tf = replay ? (info?.tf ?? roundTf) : tf
  const markets = replay ? rp.markets : feed.markets[tf]
  const clock = replay ? (t == null ? (info?.start ?? round) : t / 1000) : null
  const pillStart = info?.start ?? round

  let conn: { cls: string; label: string; mock: boolean } | null = null
  if (replay) {
    if (rp.socket !== 'open') conn = { cls: 'down', label: 'Replay disconnected', mock: false }
  } else {
    const live = liveState(feed)
    if (live.cls !== 'ok') conn = { ...live, mock: feed.mock }
  }

  return (
    <ClockContext.Provider value={clock}>
      <div className={`app ${replay ? 'replay' : ''}`}>
        <div className="corner">
          {conn && (
            <div className={`conn ${conn.cls}`} role="status">
              <i />
              {conn.label}
              {conn.mock && ' · mock'}
            </div>
          )}
          {!replay && (
            <div className="tf-switch" role="group" aria-label="Round length">
              {TFS.map((x) => (
                <button
                  key={x}
                  type="button"
                  className={x === tf ? `on ${x === '15m' ? 'on-15' : ''}` : ''}
                  aria-pressed={x === tf}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => setTf(x)}
                >
                  {x}
                </button>
              ))}
            </div>
          )}
        </div>
        <main className="scroll">
          <Grid markets={markets} tf={shownTf} focus={focus} onFocus={setFocus} />
        </main>
        {replay && (
          <>
            {pillStart != null && (
              <div className="rp-pill">
                REPLAY ·{' '}
                {pillDate
                  .format(pillStart * 1000)
                  .replace(',', '')
                  .toUpperCase()}{' '}
                · {info?.speed ?? 1}×
              </div>
            )}
            <Transport
              replay={info}
              t={t}
              roundNo={pillStart != null ? roundOfDay(pillStart, TF_SECS[shownTf]) : null}
              onPlay={togglePlay}
              onSeek={(ms) => send({ cmd: 'seek', t: ms })}
              onStep={(d) => t != null && send({ cmd: 'seek', t: t + d })}
              onRound={stepRound}
              onSpeed={(x) => send({ cmd: 'speed', x })}
            />
          </>
        )}
        {drawer && (
          <Drawer
            view={drawer}
            mode={mode}
            rounds={rp.rounds}
            socketOpen={rp.socket === 'open'}
            send={send}
            onView={setDrawer}
            onLive={goLive}
            onCoin={(c) => {
              setFocus(c)
              setDrawer(null)
            }}
            onLoad={(start) => load(start, tf)}
            tf={tf}
            onTf={setTf}
            current={round}
          />
        )}
      </div>
    </ClockContext.Provider>
  )
}
