# c1000

Realtime order books for Polymarket's 5-minute crypto Up/Down markets (BTC, ETH, SOL, XRP).

- `server/` — Rust (axum + tokio). Connects to Polymarket's market websocket, keeps the
  Up/Down books for the current round, rolls to the next round every 5 minutes, and pushes
  JSON to browsers on `ws://localhost:8080/ws`.
- `web/` — React + TypeScript (Vite). Grid of order-book panels; click a panel or press
  `1`–`4` to focus, `Esc` to go back.

## Run

```sh
pnpm install && pnpm --dir web install
pnpm dev          # live data (server :8080 + web :5173)
pnpm dev:mock     # fake data, no network needed
pnpm lint
```

Polymarket is blocked on some ISPs (e.g. Telkomsel). Use a VPN such as 1.1.1.1 for live mode.

## Wire format (server → web)

- `status` — `{ upstream: "connected" | "connecting" | "down", mock }`
- `snapshot` — all 4 markets; sent on connect and at each round change
- `market` — one market's full state, throttled to ~10/s per market

A market has `coin`, `title`, `slug`, `start`/`end` (unix seconds), `up` and `down` books
(`bids`/`asks`, best first, max 15 levels, price 0..1, size in shares), `stats`
(`open`/`high`/`low` of the Up mid, `volume`, `trades`) and `lastTrade`.
Types live in `server/src/protocol.rs` and `web/src/lib/protocol.ts`.
