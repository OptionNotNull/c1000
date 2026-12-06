# c1000

Realtime order books + trade tape for Polymarket's 5- and 15-minute crypto Up/Down markets
(BTC, ETH, SOL, XRP). Rust server streams to a React web UI. Local-only for now.

## Layout

- `server/` — Rust (axum, tokio, tokio-tungstenite, reqwest). Wire types in `src/protocol.rs`.
  - `market_lookup.rs` finds the current round via Gamma API slug `{coin}-updown-{5m|15m}-{ts}`
    (`ts = now - now % 300|900`; `Tf` in `protocol.rs`). Each timeframe runs its own round loop.
  - `polymarket_ws.rs` subscribes to `wss://ws-subscriptions-clob.polymarket.com/ws/market`
    (events: `book`, `price_change`, `last_trade_price`); reconnects per round.
  - `book.rs` holds books/stats/trades and throttles `market` messages (~10/s per market).
  - `mock.rs` fake feed for `--mock`.
- `web/` — React + TypeScript (Vite), plain CSS (`src/styles.css` tokens), no UI kit.
  Types in `src/lib/protocol.ts` must mirror `server/src/protocol.rs` — change both together.

## Commands (root)

```sh
pnpm dev        # live: server :8080 + web :5173
pnpm dev:mock   # no network needed
pnpm lint       # cargo clippy -D warnings + eslint/prettier
pnpm build
cargo test --manifest-path server/Cargo.toml
```

## Gotchas

- Polymarket domains are blocked by the user's ISP (Telkomsel "Internet Baik" — TLS cert
  for `internetbaik.telkomsel.com`). Live mode needs the user's 1.1.1.1 VPN on; use
  `--mock` otherwise.
- Up and Down are one book mirrored: Down price = 1 − Up price, same sizes.
- Prices on the wire are 0..1; the UI shows cents. Trade `ts` is unix **ms**; market
  `start`/`end` are unix **seconds**.
- Right after start or a round change, books are briefly empty and `open/high/low` can be null.

## UI conventions (agreed with the user)

- Light mode only. No dark mode, no theme switcher.
- Stockbit-style dense order book: IBM Plex Sans + Plex Mono, tabular numbers, thin borders.
  Bid/offer coloured vs round open (green above, red below). Up label green, Down red.
- Grid of 4 panels fills the window; book rows auto-fit the available height.
- Keyboard-first: `1`–`4` focus a coin, `T` toggles 5m/15m (live only; saved in localStorage; replay is 5m only), `Enter` on a tabbed panel, `Esc` back. No back
  buttons or hint text. Focus view = panel + 480px trades column on the right.
- No top bar. Bottom-right overlay: 5m/15m switch (live only) and a connection pill only when not live.
- Labels: "Shares" (not "Lot"), "Side" (not "Code").

## Working conventions

- Commit with the `commit-work` skill, Conventional Commits, split server vs web commits.
- Use pnpm scripts for tasks — don't add `just`, Makefiles, or Python tooling.
- Verify UI changes in the browser (live or `--mock`) before reporting done; stop dev
  servers afterwards.

## Deploy

- Live at https://c1000.estradax.com on `vps-1`. Every push to `main` runs CI (`.github/workflows/ci.yml`):
  checks → image `ghcr.io/optionnotnull/c1000:<sha>` → SSH deploy (forced command `deploy c1000 <sha>`).
- One container serves the built web page (`C1000_STATIC`) and `/ws`. Server config lives in
  `~/project/infrax` (`hosts/vps-1/services/c1000`, `edge/sites/c1000.caddy`); see its `docs/DEPLOY.md`.
- Rollback: `~/project/infrax/bin/deploy c1000 <previous-sha>`.
