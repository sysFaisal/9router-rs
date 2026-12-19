# 9router-rs — Tech Stack

9router-rs is a Rust + Vue port of 9Router (originally Next.js + JavaScript).
Folder structure and file names stay 1:1 with the upstream `9router` repo.
This is not a fork running side by side — it's a gradual, folder-by-folder port.

| Layer | Choice (fixed) | Notes |
|---|---|---|
| Backend | **Rust + Axum** (`axum`, `tokio`, `tower-http`) | One binary `9router-rs` (package `router9-rs`). No Node/Next at runtime. |
| DB | **SQLite via SQLx** (`sqlx` feature `sqlite`, `runtime-tokio`) | Schema v2, 11 tables, following `src/lib/db/schema.rs`. File: `$DATA_DIR/db/data.sqlite`. |
| HTTP client | `reqwest` + `wreq` | Provider OAuth and upstream proxying. SSE streams pass through untouched, never buffered. |
| Frontend | **Vue 3 + Vite** (`vue`, `vue-router`, `pinia`, Tailwind CSS v4) | `.vue` SFCs at 1:1 locations with the upstream React components in `src/app/`. Build output: `vue-dist/`. |
| Frontend embedding | `rust-embed` (`src/embedded_frontend.rs`) | `vue-dist/` is baked into the binary on release builds; debug builds read from disk. Releases are self-contained. |
| Frontend toolchain | **npm** (`npm install`, `npm run build`, `npm run dev`) | Node is only for building/developing the frontend. The Rust binary needs no Node at all. Bun is not this project's toolchain. |
| CLI launcher | **Rust** (`cli/`, package `router9-rs-cli`, binary `9router-rs`) | Finds the server binary, forwards `--port`/`--host`/`DATA_DIR`, waits for HTTP, opens the dashboard. |
| Provider auth | Rust (`reqwest`), following upstream `src/lib/oauth/` | Gemini = `authorization_code`, OpenCode Console & Kiro = `device_code` (Kiro via AWS SSO OIDC + client registration). No separate service. |
| WASM | **Rejected** | The dashboard is forms/tables/charts/modals. Vue wins on component ecosystem and porting speed from React. WASM only pays off with heavy in-browser computation — no such case yet. |

## 1:1 porting rules

- File names follow upstream: `foo.js` (backend) → `foo.rs`,
  `Foo.js` (React component) → `Foo.vue`. JS files still present in the frontend
  (`src/main.js`, router, constants, component `index.js`) belong to the Vue app,
  not to the old backend.
- `open-sse/` is fully Rust (no `.js` left); the `src/` backend is mostly `.rs`.
- Upstream `route.js` files become Rust handlers registered in `src/proxy.rs`
  (the main router), not framework route files. Unregistered routes:
  `/api/*` → JSON 404, `/v1/{*path}` → JSON 501.
- Non-code files (images, `LICENSE`, `.env.example`, …) are copied as-is.
- Dropped from the port: Next.js config (`next.config.mjs`, `postcss.config.mjs`,
  `jsconfig.json`, `eslint.config.mjs`), the old root `package.json`, `.nvmrc`,
  and the `gitbook/` folder (a separate Next.js site, not part of the app).

## Running

```bash
# Build the frontend once (for embedding):
npm install
npm run build        # → vue-dist/

# Backend:
cargo build --release
./target/release/9router-rs    # port 20228, Vue dashboard embedded

# Frontend development mode:
npm run dev          # Vite port 5173, proxies /api and /v1 to localhost:20228
cargo run            # Axum backend on 20228 (debug: reads vue-dist from disk)
```

Env follows `.env.example` (`PORT`, `DATA_DIR`, `JWT_SECRET`,
`INITIAL_PASSWORD`, `API_KEY_SECRET`). SQLite DB at `$DATA_DIR/db/data.sqlite`,
default `~/.9router-rs`. 9router-rs does **not** read `~/.9router` automatically —
point `DATA_DIR` at an old 9Router data folder to reuse its database
(schema and JSON formats are preserved 1:1; rules in `PLAN.md`).
