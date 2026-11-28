import { memo, useLayoutEffect, useRef, useState } from 'react'
import { cents, mid, shares, tone, total } from '../lib/format'
import type { Book as BookT } from '../lib/protocol'
import { FlashCell } from './Flash'

interface Props {
  side: 'up' | 'down'
  book: BookT | undefined
  /** Reference price for coloring (open for Up, 1-open for Down). */
  ref0: number | null
  /** Row height in px (td height incl. border); rows are fitted to the available height. */
  rowH: number
  loading: boolean
}

/** Header row + footer row heights (px) inside the table. */
const CHROME = 52

function useFitRows(rowH: number) {
  const ref = useRef<HTMLDivElement>(null)
  const [rows, setRows] = useState(6)
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const fit = () => setRows(Math.max(3, Math.floor((el.clientHeight - CHROME) / rowH)))
    fit()
    const ro = new ResizeObserver(fit)
    ro.observe(el)
    return () => ro.disconnect()
  }, [rowH])
  return [ref, rows] as const
}

export const Book = memo(function Book({ side, book, ref0, rowH, loading }: Props) {
  const [bodyRef, levels] = useFitRows(rowH)
  const bids = book?.bids.slice(0, levels) ?? []
  const asks = book?.asks.slice(0, levels) ?? []
  const max = Math.max(1e-9, ...bids.map((l) => l.size), ...asks.map((l) => l.size))
  const bt = total(bids)
  const at = total(asks)
  const ratio = bt + at > 0 ? (bt / (bt + at)) * 100 : 50
  const m = mid(book)

  return (
    <div className="book">
      <div className="book-label">
        <span className={side === 'up' ? 'up' : 'down'}>{side.toUpperCase()}</span>
        <span className="num dim">{m == null ? '' : `${cents(m)}¢`}</span>
      </div>
      <div className="book-body" ref={bodyRef}>
        <table className="book-table">
          <thead>
            <tr>
              <th>Shares</th>
              <th>Bid</th>
              <th>Offer</th>
              <th>Shares</th>
            </tr>
          </thead>
          <tbody>
            {loading ? (
              <tr className="waiting">
                <td colSpan={4} style={{ height: `${levels * rowH}px` }}>
                  Waiting for data…
                </td>
              </tr>
            ) : (
              Array.from({ length: levels }, (_, i) => {
                const b = bids[i]
                const a = asks[i]
                return (
                  <tr key={i} className={i === 0 ? 'best' : undefined}>
                    <FlashCell className="sz bid-sz" value={b?.size ?? null}>
                      {b && (
                        <>
                          <span
                            className="bar bar-bid"
                            style={{ width: `${(b.size / max) * 100}%` }}
                          />
                          <span className="sz-n">{shares(b.size)}</span>
                        </>
                      )}
                    </FlashCell>
                    <FlashCell
                      className={`px ${b ? tone(b.price, ref0) : ''}`}
                      value={b?.price ?? null}
                    >
                      {b ? cents(b.price) : ''}
                    </FlashCell>
                    <FlashCell
                      className={`px ${a ? tone(a.price, ref0) : ''}`}
                      value={a?.price ?? null}
                    >
                      {a ? cents(a.price) : ''}
                    </FlashCell>
                    <FlashCell className="sz ask-sz" value={a?.size ?? null}>
                      {a && (
                        <>
                          <span
                            className="bar bar-ask"
                            style={{ width: `${(a.size / max) * 100}%` }}
                          />
                          <span className="sz-n">{shares(a.size)}</span>
                        </>
                      )}
                    </FlashCell>
                  </tr>
                )
              })
            )}
          </tbody>
          <tfoot>
            <tr>
              <td className="num">{loading ? '' : shares(bt)}</td>
              <td colSpan={2}>
                <div className="ratio">
                  <div className="ratio-b" style={{ width: `${ratio}%` }} />
                </div>
              </td>
              <td className="num">{loading ? '' : shares(at)}</td>
            </tr>
          </tfoot>
        </table>
      </div>
    </div>
  )
})
