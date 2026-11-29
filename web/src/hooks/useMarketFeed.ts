import { useEffect, useReducer } from 'react'
import { isCoin, type Coin, type Market, type ServerMessage, type Upstream } from '../lib/protocol'

export type SocketState = 'connecting' | 'open' | 'closed'

export interface FeedState {
  markets: Record<Coin, Market | null>
  upstream: Upstream | null
  mock: boolean
  socket: SocketState
}

type Action = { kind: 'msg'; msg: ServerMessage } | { kind: 'socket'; state: SocketState }

const initial: FeedState = {
  markets: { btc: null, eth: null, sol: null, xrp: null },
  upstream: null,
  mock: false,
  socket: 'connecting',
}

function reducer(s: FeedState, a: Action): FeedState {
  if (a.kind === 'socket') return s.socket === a.state ? s : { ...s, socket: a.state }
  const m = a.msg
  switch (m.type) {
    case 'snapshot': {
      const markets = { ...s.markets }
      for (const mk of m.markets) if (isCoin(mk.coin)) markets[mk.coin] = mk
      return { ...s, markets }
    }
    case 'market':
      if (!isCoin(m.market.coin)) return s
      // Only the changed coin gets a new object identity -> memoized panels skip others.
      return { ...s, markets: { ...s.markets, [m.market.coin]: m.market } }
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
