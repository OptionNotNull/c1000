import { useEffect, useMemo, useRef, useState } from 'react'
import { int, usd } from '../lib/format'
import {
  COINS,
  TFS,
  TF_SECS,
  type Coin,
  type ReplayCommand,
  type Round,
  type Tf,
} from '../lib/protocol'

export type DrawerView = 'menu' | 'picker'
type Mode = 'live' | 'replay'

interface Props {
  view: DrawerView
  mode: Mode
  rounds: Round[] | null
  socketOpen: boolean
  send: (c: ReplayCommand) => boolean
  onView: (v: DrawerView | null) => void
  onLive: () => void
  onCoin: (c: Coin) => void
  onLoad: (start: number) => void
  /** Round to preselect in the picker (the one being replayed). */
  current: number | null
  /** Round length the picker lists; shared with the live grid. */
  tf: Tf
  onTf: (tf: Tf) => void
}

const MENU = ['live', 'replay', ...COINS] as const
type Item = (typeof MENU)[number]

const hm = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false })
const dayFmt = new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric' })

/** Local midnight `back` days ago, and the next midnight, as unix seconds. */
function dayRange(back: number): [number, number] {
  const d = new Date()
  d.setHours(0, 0, 0, 0)
  d.setDate(d.getDate() - back)
  const from = d.getTime() / 1000
  d.setDate(d.getDate() + 1)
  return [from, d.getTime() / 1000]
}

function dayLabel(back: number): string {
  if (back === 0) return 'Today'
  return dayFmt.format(dayRange(back)[0] * 1000).replace(',', '')
}

const DAYS = [6, 5, 4, 3, 2, 1, 0] // days back, Today rightmost

export function Logo({ size = 22 }: { size?: number }) {
  return <img src="/favicon.svg" width={size} height={size} alt="" />
}

function Res({ r, label }: { r: 'up' | 'down' | null; label?: string }) {
  if (r == null) return null
  return (
    <span className={`res ${r === 'up' ? 'u' : 'd'}`}>{label ?? (r === 'up' ? 'UP' : 'DN')}</span>
  )
}

function Kbd({ k }: { k: string }) {
  return <kbd className="k">{k}</kbd>
}

export function Drawer(props: Props) {
  const { view, mode, onView, onLive, onCoin } = props
  const [cursor, setCursor] = useState<number>(() => (mode === 'replay' ? 1 : 0))

  const choose = (it: Item) => {
    if (it === 'live') onLive()
    else if (it === 'replay') onView('picker')
    else onCoin(it)
  }

  useEffect(() => {
    if (view !== 'menu') return
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const k = e.key
      if (k === 'Escape' || k === '[') onView(null)
      else if (k === 'ArrowDown') setCursor((c) => (c + 1) % MENU.length)
      else if (k === 'ArrowUp') setCursor((c) => (c - 1 + MENU.length) % MENU.length)
      else if (k === 'Enter') choose(MENU[cursor])
      else if (k === 'l' || k === 'L') onLive()
      else if (k === 'r' || k === 'R') onView('picker')
      else if (Number(k) >= 1 && Number(k) <= COINS.length) onCoin(COINS[Number(k) - 1])
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const active: Item = view === 'picker' || mode === 'replay' ? 'replay' : 'live'
  const menu = (
    <nav className="drawer-menu" aria-label="Menu">
      <div className="dh">
        <Logo />
        <span className="brand">c1000</span>
      </div>
      <ul className="menu">
        {(['live', 'replay'] as const).map((it, i) => (
          <li
            key={it}
            className={`${active === it ? 'on' : ''} ${cursor === i && view === 'menu' ? 'cur' : ''}`}
            onClick={() => choose(it)}
            onMouseEnter={() => setCursor(i)}
          >
            {it === 'live' ? (
              <svg viewBox="0 0 16 16">
                <circle cx="8" cy="8" r="2.2" />
                <path d="M3.5 3.5a6.4 6.4 0 0 0 0 9M12.5 3.5a6.4 6.4 0 0 1 0 9" />
              </svg>
            ) : (
              <svg viewBox="0 0 16 16">
                <path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9M2.5 2.5v2.6h2.6" />
                <path d="M7 5.8v4.4L10.3 8z" />
              </svg>
            )}
            {it === 'live' ? 'Live' : 'Replay'}
            <Kbd k={it === 'live' ? 'L' : 'R'} />
          </li>
        ))}
      </ul>
      <div className="menu-sec">Coins</div>
      <ul className="menu menu-coins">
        {COINS.map((c, j) => {
          const i = j + 2
          return (
            <li
              key={c}
              className={cursor === i && view === 'menu' ? 'cur' : ''}
              onClick={() => onCoin(c)}
              onMouseEnter={() => setCursor(i)}
            >
              <img src={`/coins/${c}.svg`} width={18} height={18} alt="" />
              {c.toUpperCase()}
              <Kbd k={String(j + 1)} />
            </li>
          )
        })}
      </ul>
    </nav>
  )

  return (
    <>
      <div className="scrim" onClick={() => onView(null)} />
      <div className={`drawer ${view === 'picker' ? 'wide' : ''}`} role="dialog" aria-modal="true">
        {view === 'picker' ? (
          <div className="split">
            {menu}
            <Picker {...props} />
          </div>
        ) : (
          menu
        )}
      </div>
    </>
  )
}

function Picker(props: Props) {
  const { rounds, socketOpen, send, onView, onLive, onLoad, current, tf, onTf } = props
  const [back, setBack] = useState(() => {
    if (current == null) return 0
    for (const b of DAYS) {
      const [f, t] = dayRange(b)
      if (current >= f && current < t) return b
    }
    return 0
  })
  const [from, to] = useMemo(() => dayRange(back), [back])
  const [sel, setSel] = useState<number | null>(current)
  const bodyRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (socketOpen) send({ cmd: 'rounds', tf, from, to })
  }, [socketOpen, tf, from, to, send])

  const list = useMemo(() => rounds ?? [], [rounds])
  let idx = list.findIndex((r) => r.start === sel)
  if (idx < 0) idx = list.findIndex((r) => r.ended)
  const row = idx >= 0 ? list[idx] : null

  useEffect(() => {
    bodyRef.current?.querySelector<HTMLElement>('tr.sel')?.scrollIntoView({ block: 'nearest' })
  }, [idx, list])

  useEffect(() => {
    const move = (d: number) => {
      if (list.length === 0) return
      const n = Math.max(0, Math.min(list.length - 1, (idx < 0 ? 0 : idx) + d))
      setSel(list[n].start)
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const k = e.key
      if (k === 'Escape') onView('menu')
      else if (k === '[') onView(null)
      else if (k === 'ArrowDown') move(1)
      else if (k === 'ArrowUp') move(-1)
      else if (k === 'PageDown') move(10)
      else if (k === 'PageUp') move(-10)
      else if (k === 'ArrowLeft') setBack((b) => Math.min(6, b + 1))
      else if (k === 'ArrowRight') setBack((b) => Math.max(0, b - 1))
      else if (k === 'Enter') {
        if (row?.ended) onLoad(row.start)
      } else if (k === 'l' || k === 'L') onLive()
      else if (k === 't' || k === 'T') onTf(tf === '5m' ? '15m' : '5m')
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const secs = TF_SECS[tf]
  const roundNo = (r: Round) => Math.floor((r.start - from) / secs) + 1
  const perDay = Math.round((to - from) / secs)

  return (
    <>
      <div className="picker">
        <div className="pk-head">
          <span className="t">Replay</span>
          <div className="days pk-tf">
            {TFS.map((x) => (
              <button
                key={x}
                type="button"
                tabIndex={-1}
                className={x === tf ? `on ${x === '15m' ? 'on-15' : ''}` : ''}
                onClick={() => onTf(x)}
              >
                {x}
              </button>
            ))}
          </div>
          <div className="days">
            {DAYS.map((b) => (
              <button
                key={b}
                type="button"
                tabIndex={-1}
                className={b === back ? 'on' : ''}
                onClick={() => setBack(b)}
              >
                {dayLabel(b)}
              </button>
            ))}
          </div>
        </div>
        <div className="rounds" ref={bodyRef}>
          <table>
            <thead>
              <tr>
                <th className="rt">Round</th>
                {COINS.map((c) => (
                  <th key={c} className="rc">
                    {c.toUpperCase()}
                  </th>
                ))}
                <th>Volume</th>
                <th>Trades</th>
              </tr>
            </thead>
            <tbody>
              {rounds == null && (
                <tr className="waiting">
                  <td colSpan={7}>{socketOpen ? 'Loading rounds…' : 'Connecting…'}</td>
                </tr>
              )}
              {rounds != null && list.length === 0 && (
                <tr className="waiting">
                  <td colSpan={7}>No recorded rounds this day</td>
                </tr>
              )}
              {list.map((r, i) => {
                const by = new Map(r.coins.map((c) => [c.coin, c]))
                const vol = r.coins.reduce((a, c) => a + c.volume, 0)
                const n = r.coins.reduce((a, c) => a + c.trades, 0)
                return (
                  <tr
                    key={r.start}
                    className={`${i === idx ? 'sel' : ''} ${r.ended ? '' : 'running'}`}
                    onClick={() => setSel(r.start)}
                    onDoubleClick={() => r.ended && onLoad(r.start)}
                  >
                    <td>
                      {hm.format(r.start * 1000)}–{hm.format(r.end * 1000)}
                    </td>
                    {COINS.map((c) => (
                      <td key={c} className="rc">
                        <Res r={by.get(c)?.result ?? null} />
                      </td>
                    ))}
                    <td>{usd(vol)}</td>
                    <td>{int(n)}</td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      </div>
      <aside className="preview">
        {row && (
          <>
            <div className="pv-head">
              <span className="tag">#{roundNo(row)}</span>
              <div className="pv-time">
                <span>{hm.format(row.start * 1000)}</span>
                <svg width="18" height="10" viewBox="0 0 18 10" aria-hidden="true">
                  <path
                    d="M1 5h15M12 1l4 4-4 4"
                    fill="none"
                    stroke="var(--dim)"
                    strokeWidth="1.4"
                  />
                </svg>
                <span className="dim">{hm.format(row.end * 1000)}</span>
              </div>
              <div className="pv-sum">
                {(['up', 'down'] as const).map((d) => {
                  const k = row.coins.filter((c) => c.result === d).length
                  return k > 0 ? (
                    <Res key={d} r={d} label={`${k} ${d === 'up' ? 'UP' : 'DN'}`} />
                  ) : null
                })}
              </div>
            </div>
            <div className="pv-coins">
              {COINS.map((c) => {
                const rc = row.coins.find((x) => x.coin === c)
                return (
                  <div className="pv-coin" key={c}>
                    <b>{c.toUpperCase()}</b>
                    <span className="num">{usd(rc?.volume)}</span>
                    <span className="num dim">{int(rc?.trades)}</span>
                    <span className="pv-res">
                      <Res r={rc?.result ?? null} />
                    </span>
                  </div>
                )
              })}
            </div>
            <div className="pv-stat">
              <div>
                <span className="k">Volume</span>
                <span className="v">{usd(row.coins.reduce((a, c) => a + c.volume, 0))}</span>
              </div>
              <div>
                <span className="k">Trades</span>
                <span className="v">{int(row.coins.reduce((a, c) => a + c.trades, 0))}</span>
              </div>
              <div>
                <span className="k">Round</span>
                <span className="v">
                  {roundNo(row)}/{perDay}
                </span>
              </div>
            </div>
            <button
              type="button"
              tabIndex={-1}
              className="cta"
              disabled={!row.ended}
              onClick={() => onLoad(row.start)}
            >
              {row.ended ? '▶ Replay round' : 'Round still running'}
            </button>
          </>
        )}
      </aside>
    </>
  )
}
