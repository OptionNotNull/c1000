import { useCallback, useEffect, useReducer, useRef } from 'react'
import {
  isCoin,
  type Coin,
  type Market,
  type ReplayCommand,
  type ReplayInfo,
  type Round,
  type Tf,
  type ServerMessage,
  type Upstream,
} from '../lib/protocol'
import { WS_URL, type SocketState } from './useMarketFeed'

export interface ReplayState {
  markets: Record<Coin, Market | null>
  upstream: Upstream | null
  mock: boolean
  socket: SocketState
  /** Rounds for the last `rounds` request; null while a request is in flight. */
  rounds: Round[] | null
  /** `from` of the last `rounds` request; replies for other ranges are stale. */
  roundsFrom: number | null
  roundsTf: Tf | null
  replay: ReplayInfo | null
  /** Replay clock, unix ms. */
  t: number | null
}

type Action =
  | { kind: 'msg'; msg: ServerMessage }
  | { kind: 'socket'; state: SocketState }
  | { kind: 'roundsPending'; tf: Tf; from: number }

const EMPTY: Record<Coin, Market | null> = { btc: null, eth: null, sol: null, xrp: null }

const initial: ReplayState = {
  markets: EMPTY,
  upstream: null,
  mock: false,
  socket: 'connecting',
  rounds: null,
  roundsFrom: null,
  roundsTf: null,
  replay: null,
  t: null,
}

function reducer(s: ReplayState, a: Action): ReplayState {
  if (a.kind === 'socket') return s.socket === a.state ? s : { ...s, socket: a.state }
  if (a.kind === 'roundsPending') return { ...s, rounds: null, roundsFrom: a.from, roundsTf: a.tf }
  const m = a.msg
  switch (m.type) {
    case 'snapshot': {
      const markets = { ...s.markets }
      for (const mk of m.markets) if (isCoin(mk.coin)) markets[mk.coin] = mk
      return { ...s, markets }
    }
    case 'market':
      if (!isCoin(m.market.coin)) return s
      return { ...s, markets: { ...s.markets, [m.market.coin]: m.market } }
    case 'status':
      return { ...s, upstream: m.upstream, mock: !!m.mock }
    case 'rounds':
      if (s.roundsFrom != null && (m.from !== s.roundsFrom || m.tf !== s.roundsTf)) return s
      return { ...s, rounds: m.rounds }
    case 'replay': {
      const { type: _type, ...info } = m
      void _type
      // A new round is loading: drop the previous round's books.
      const reset = info.state === 'loading' && s.replay?.state !== 'loading'
      return {
        ...s,
        replay: info,
        markets: reset ? EMPTY : s.markets,
        t: reset ? null : s.t,
      }
    }
    case 'clock':
      return { ...s, t: m.t }
    default:
      return s
  }
}

// Same server as the live feed, `/replay` instead of `/ws`.
const REPLAY_URL = WS_URL.replace(/\/ws(?=$|[?#])/, '/replay')

/** Replay session socket; open only while `enabled`. */
export function useReplayFeed(enabled: boolean) {
  const [state, dispatch] = useReducer(reducer, initial)
  const wsRef = useRef<WebSocket | null>(null)

  useEffect(() => {
    if (!enabled) return
    let ws: WebSocket | null = null
    let retry = 0
    let timer: number | undefined
    let stopped = false

    const connect = () => {
      dispatch({ kind: 'socket', state: 'connecting' })
      ws = new WebSocket(REPLAY_URL)
      wsRef.current = ws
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
      wsRef.current = null
      dispatch({ kind: 'socket', state: 'connecting' })
    }
  }, [enabled])

  const send = useCallback((c: ReplayCommand) => {
    const ws = wsRef.current
    if (ws?.readyState !== WebSocket.OPEN) return false
    if (c.cmd === 'rounds') dispatch({ kind: 'roundsPending', tf: c.tf, from: c.from })
    ws.send(JSON.stringify(c))
    return true
  }, [])

  return { state, send }
}
