# MarketPulse

Forex and gold intelligence dashboard with market cards, sentiment/indicator panels, a market-session tracker, and a news panel. Built with a Rust axum server, a Leptos + WebAssembly frontend, and a small core/provider crate split.

## Run locally

Requirements: Rust/cargo, `trunk`, the `wasm32-unknown-unknown` target, and `wasm-bindgen-cli` 0.2.130.

```bash
cd /path/to/marketpulse/web
trunk build

cd ..
cargo build -p marketpulse-server

mkdir -p "$HOME/marketpulse-data"
MARKETPULSE_DB="$HOME/marketpulse-data/marketpulse.db" PORT=8080 \
  ./target/debug/marketpulse-server
```

Open http://127.0.0.1:8080. The server binds to localhost only.

The server embeds `web/dist` at build time, so after editing frontend code run `trunk build` and rebuild the server before restarting. If the embed does not pick up fresh assets, touch `crates/server/src/assets.rs` and rebuild.

## Layout

- `crates/core` — indicators, sentiment scoring, market sessions
- `crates/providers` — market/news data providers
- `crates/server` — HTTP API, persistence, settings, static asset serving
- `web` — Leptos frontend (`src/main.rs`, `index.html`)

## Notes

Market data comes from the configured providers. If no economic-calendar/news provider is configured, the news panel says so and does not fabricate events.