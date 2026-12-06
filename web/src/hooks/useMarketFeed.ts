import { useEffect, useReducer } from 'react'
import {
  isCoin,
  isTf,
  type Coin,
  type Market,
  type ServerMessage,
  type Tf,
  type Upstream,
} from '../lib/protocol'

export type SocketState = 'connecting' | 'open' | 'closed'

export interface FeedState {
  markets: Record<Tf, Record<Coin, Market | null>>
  upstream: Upstream | null
  mock: boolean
  socket: SocketState
}

type Action = { kind: 'msg'; msg: ServerMessage } | { kind: 'socket'; state: SocketState }

const initial: FeedState = {
  markets: {
    '5m': { btc: null, eth: null, sol: null, xrp: null },
    '15m': { btc: null, eth: null, sol: null, xrp: null },
  },
  upstream: null,
  mock: false,
  socket: 'connecting',
}

function reducer(s: FeedState, a: Action): FeedState {
  if (a.kind === 'socket') return s.socket === a.state ? s : { ...s, socket: a.state }
  const m = a.msg
  switch (m.type) {
    case 'snapshot': {
      const markets = { '5m': { ...s.markets['5m'] }, '15m': { ...s.markets['15m'] } }
      for (const mk of m.markets) if (isCoin(mk.coin) && isTf(mk.tf)) markets[mk.tf][mk.coin] = mk
      return { ...s, markets }
    }
    case 'market': {
      const mk = m.market
      if (!isCoin(mk.coin) || !isTf(mk.tf)) return s
      // Only the changed market gets a new object identity -> memoized panels skip others.
      return { ...s, markets: { ...s.markets, [mk.tf]: { ...s.markets[mk.tf], [mk.coin]: mk } } }
    }
    case 'status':
      return { ...s, upstream: m.upstream, mock: !!m.mock }
    default:
      return s
  }
}

// Dev: the Rust server on :8080. Production: same host that served the page.
export const WS_URL: string =
  import.meta.env.VITE_WS_URL ??
  (import.meta.env.DEV
    ? 'ws://localhost:8080/ws'
    : `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`)

export function useMarketFeed(): FeedState {
  const [state, dispatch] = useReducer(reducer, initial)

  useEffect(() => {
    let ws: WebSocket | null = null
    let retry = 0
    let timer: number | undefined
    let stopped = false

    const connect = () => {
      dispatch({ kind: 'socket', state: 'connecting' })
      ws = new WebSocket(WS_URL)
      ws.onopen = () => {
        retry = 0
        dispatch({ kind: 'socket', state: 'open' })
      }
      ws.onmessage = (ev) => {
        try {
          dispatch({ kind: 'msg', msg: JSON.parse(ev.data as string) as ServerMessage })
        } catch {
          /* ignore malformed frame */
        }
      }
      ws.onclose = () => {
        if (stopped) return
        dispatch({ kind: 'socket', state: 'closed' })
        const delay = Math.min(10_000, 500 * 2 ** retry) * (0.8 + Math.random() * 0.4)
        retry++
        timer = window.setTimeout(connect, delay)
      }
    }
    connect()

    return () => {
      stopped = true
      window.clearTimeout(timer)
      ws?.close()
    }
  }, [])

  return state
}
