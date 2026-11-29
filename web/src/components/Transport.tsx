import { useRef, useState, type PointerEvent as RPointerEvent } from 'react'
import { SPEEDS, type ReplayInfo } from '../lib/protocol'

interface Props {
  replay: ReplayInfo | null
  /** Replay clock, unix ms. */
  t: number | null
  /** Round number within its local day (1-based) and rounds per day. */
  roundNo: [number, number] | null
  onPlay: () => void
  onSeek: (tMs: number) => void
  onStep: (dMs: number) => void
  onRound: (d: -1 | 1) => void
  onSpeed: (x: number) => void
}

const hms = new Intl.DateTimeFormat('en-GB', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
})
const hm = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false })

const Icon = {
  prev: <path d="M2 1h2v10H2zM11 1v10L4.5 6z" />,
  back: <path d="M6 1v10L0 6zM12 1v10L6 6z" />,
  play: <path d="M2.5 1v10l8.5-5z" />,
  pause: <path d="M2 1h3v10H2zM7 1h3v10H7z" />,
  fwd: <path d="M0 1v10l6-5zM6 1v10l6-5z" />,
  next: <path d="M8 1h2v10H8zM1 1v10l6.5-5z" />,
}

function Btn(p: { title: string; icon: keyof typeof Icon; cls?: string; on: () => void }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      className={`tbtn ${p.cls ?? ''}`}
      title={p.title}
      aria-label={p.title}
      onClick={p.on}
    >
      <svg viewBox="0 0 12 12" aria-hidden="true">
        {Icon[p.icon]}
      </svg>
    </button>
  )
}

export function Transport({ replay, t, roundNo, onPlay, onSeek, onStep, onRound, onSpeed }: Props) {
  const start = replay?.start ?? null
  const end = replay?.end ?? null
  const ready = replay?.state === 'ready' && start != null && end != null
  const loading = replay?.state === 'loading'
  const error = replay?.state === 'error' ? (replay.error ?? 'Replay error') : null

  const scrubRef = useRef<HTMLDivElement>(null)
  const [hover, setHover] = useState<number | null>(null) // fraction 0..1
  const [drag, setDrag] = useState<number | null>(null) // fraction while dragging
  const lastSeek = useRef(0)

  const span = ready ? (end - start) * 1000 : 1
  const played = ready && t != null ? Math.min(1, Math.max(0, (t - start * 1000) / span)) : 0
  const pos = drag ?? played

  const frac = (e: RPointerEvent) => {
    const r = scrubRef.current!.getBoundingClientRect()
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width))
  }
  const seekTo = (f: number, force: boolean) => {
    if (!ready) return
    const now = performance.now()
    if (!force && now - lastSeek.current < 80) return
    lastSeek.current = now
    onSeek(Math.round(start * 1000 + f * span))
  }

  const buckets = replay?.buckets ?? []
  const maxV = Math.max(1e-9, ...buckets.map((b) => b.v))
  const ticks = ready
    ? Array.from({ length: 6 }, (_, i) => (start + i * ((end - start) / 5)) * 1000)
    : []

  let clock
  if (error) clock = <span className="clock err">{error}</span>
  else if (loading) clock = <span className="clock dim">Loading round…</span>
  else if (ready)
    clock = (
      <span className="clock">
        {hms.format(start * 1000 + pos * span)}
        <span className="clock-end"> / {hm.format(end * 1000)}</span>
      </span>
    )
  else clock = <span className="clock dim">--:--:--</span>

  return (
    <div className={`transport ${loading ? 'loading' : ''}`}>
      <span className="tgroup">
        <Btn title="Previous round" icon="prev" on={() => onRound(-1)} />
        <Btn title="Back 5s" icon="back" on={() => onStep(-5000)} />
        <Btn
          title={replay?.playing ? 'Pause' : 'Play'}
          icon={replay?.playing ? 'pause' : 'play'}
          cls="play"
          on={onPlay}
        />
        <Btn title="Forward 5s" icon="fwd" on={() => onStep(5000)} />
        <Btn title="Next round" icon="next" on={() => onRound(1)} />
      </span>
      {clock}
      <div
        className={`scrub ${ready ? '' : 'off'}`}
        ref={scrubRef}
        onPointerMove={(e) => {
          const f = frac(e)
          setHover(f)
          if (drag != null) {
            setDrag(f)
            seekTo(f, false)
          }
        }}
        onPointerLeave={() => setHover(null)}
        onPointerDown={(e) => {
          if (!ready) return
          e.currentTarget.setPointerCapture(e.pointerId)
          const f = frac(e)
          setDrag(f)
          seekTo(f, true)
        }}
        onPointerUp={(e) => {
          if (drag == null) return
          seekTo(frac(e), true)
          setDrag(null)
        }}
        onPointerCancel={() => setDrag(null)}
      >
        <div className="ticks">
          {ticks.map((ms, i) => (
            <span key={i}>{i === 0 || i === 5 ? hm.format(ms) : `:${hm.format(ms).slice(3)}`}</span>
          ))}
        </div>
        <div className="vol">
          {buckets.map((b, i) => (
            <i
              key={i}
              className={`${b.up ? 'u' : 'd'} ${(i + 0.5) / buckets.length <= pos ? 'done' : ''}`}
              style={{ height: `${Math.max(4, (b.v / maxV) * 100)}%` }}
            />
          ))}
        </div>
        {ready && hover != null && (
          <span className="hover" style={{ left: `${hover * 100}%` }}>
            {hms.format(start * 1000 + hover * span)}
          </span>
        )}
        <div className="track" />
        <div className="fill" style={{ width: `${pos * 100}%` }} />
        {ready && <div className="head" style={{ left: `${pos * 100}%` }} />}
      </div>
      <div className="speed" role="group" aria-label="Speed">
        {SPEEDS.map((x) => (
          <button
            key={x}
            type="button"
            tabIndex={-1}
            className={replay?.speed === x ? 'on' : ''}
            onClick={() => onSpeed(x)}
          >
            {x}×
          </button>
        ))}
      </div>
      {roundNo && (
        <span className="rnav">
          round {roundNo[0]}/{roundNo[1]}
        </span>
      )}
    </div>
  )
}
