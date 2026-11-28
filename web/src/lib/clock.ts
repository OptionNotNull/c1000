import { useSyncExternalStore } from 'react'

// One shared 1s ticker for all countdowns.
let now = Date.now() / 1000
const subs = new Set<() => void>()
let timer: number | undefined

function subscribe(cb: () => void) {
  subs.add(cb)
  if (timer === undefined) {
    timer = window.setInterval(() => {
      now = Date.now() / 1000
      subs.forEach((f) => f())
    }, 1000)
  }
  return () => {
    subs.delete(cb)
    if (subs.size === 0) {
      window.clearInterval(timer)
      timer = undefined
    }
  }
}

export function useNow(): number {
  return useSyncExternalStore(subscribe, () => now)
}
