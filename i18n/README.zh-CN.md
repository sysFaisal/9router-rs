# 9router-rs

> The full documentation lives in the [main README](../../README.md) (English).
> This page is a short summary in your language.

9router-rs is a Rust + Vue port of [9Router](https://github.com/decolua/9router):
a local AI gateway with a single OpenAI-compatible endpoint
(`http://localhost:20228/v1`), routing to 40+ upstream providers,
automatic fallback between models and accounts, token savings via RTK,
and a Vue dashboard to manage it all.

## Quick start

```bash
cp .env.example .env        # set JWT_SECRET and INITIAL_PASSWORD
npm install                 # frontend build only (Node)
npm run build               # Vue → vue-dist/
cargo build --release       # Rust binary (Vue embedded)
./target/release/9router-rs # port 20228
```

Or with Docker: `docker build -t 9router-rs .` — see [DOCKER.md](../../DOCKER.md).

## In short

- Backend: Rust + Axum; DB: SQLite (SQLx), default data dir `~/.9router-rs`.
- Frontend: Vue 3 + Vite, build output served from disk (`vue-dist/`) by the Axum server.
- Architecture & development: [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) and [CLAUDE.md](../../CLAUDE.md).
