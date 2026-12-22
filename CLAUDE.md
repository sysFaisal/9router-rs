# CLAUDE.md

Short guide for AI agents and contributors working in this repo.
See `docs/ARCHITECTURE.md` for the system map and `TECH_STACK.md` for stack rules.

## What this is

**9router-rs** — a 1:1 Rust + Vue port of 9Router (originally Next.js + JavaScript).
A local AI gateway with one OpenAI-compatible endpoint (`/v1/*`), a Vue dashboard,
routing to 40+ upstream providers with format translation, model-combo fallback,
multi-account fallback, OAuth/API-key credential management, automatic token refresh,
quota/usage tracking, and optional cloud sync.

Two Rust binaries live here (versions in root `Cargo.toml` and `cli/Cargo.toml`, both 0.5.123):

- **Server** (root `Cargo.toml`, package `router9-rs`, binary `9router-rs`) — Axum + SQLx/SQLite + Vue SPA served from disk.
- **CLI launcher** (`cli/`, package `router9-rs-cli`, binary `9router-rs`) — finds the server binary, forwards `--port`/`--host`/`DATA_DIR`, opens the dashboard. `connect`/`show`/`xai video` run without a local server.

Folder structure is preserved 1:1 from upstream 9Router:
`src/` (Rust backend + Vue frontend), `open-sse/` (Rust routing/translation engine),
`cli/` (Rust launcher), `tests/`.

## Commands

From the repo root:

```bash
cp .env.example .env                 # set JWT_SECRET + INITIAL_PASSWORD
npm install                          # frontend Vue (dev only, not runtime)
npm run build                        # Vue → vue-dist/ (served from disk by the server)
cargo build --release                # binary target/release/9router-rs (ship vue-dist/ beside it)
./target/release/9router-rs          # port 20228, dashboard at http://localhost:20228
npm run dev                          # Vite :5173, proxies /api + /v1 → localhost:20228
cargo run                            # backend only (dev, serves vue-dist/)
cargo test --test harness            # Rust integration tests (tests/harness.rs)
docker build -t 9router-rs .         # multi-stage: Node builds Vue → Rust → Debian slim
```

- Default port **20228** (dashboard at `/`, API at `/v1`).
- There is no dedicated linter; validate with `cargo build` + `cargo test --test harness` + `npm run build`.
- Bun is **not** this project's toolchain — the frontend builds with npm/Vite (see Dockerfile). Don't add Bun commands to docs or scripts.

CLI launcher (`cli/`):

```bash
cd cli && cargo build --release
./target/release/9router-rs               # start server + open browser
./target/release/9router-rs connect       # without a local server
```

Tests (Rust, in `tests/`):

```bash
cargo test --test harness            # registry + translator fixture contracts
cargo test                           # binary unit tests + harness target
```

`autotests = false` in the root `Cargo.toml` — only the `harness` target
(`tests/harness.rs`) is registered. Everything else under `tests/` is a
`ponytail:` mirror stub of the upstream vitest suite, converted one by one.
Upstream suite: ~938 pass / ~64 fail across 520 `*.test.js` files —
don't target a fully green port; see `tests/README.md`.

## Architecture (short version)

Full detail in `docs/ARCHITECTURE.md`. Request flow:

```text
Browser / CLI tool
  → Axum router (src/proxy.rs): /v1/* gateway, /api/* management API, rest = Vue SPA (vue-dist/ via ServeDir)
  → src/sse/handlers/chat.rs        (parse, combo expansion, account-selection loop)
  → open-sse/handlers/chatCore.rs   (detect source format, translate, dispatch executor, retry/refresh, stream setup)
  → open-sse/executors/*            (per-provider upstream call; default.rs for OpenAI-compatible providers)
  → open-sse/translator/*           (client format ↔ provider format)
  → SSE back to the client
```

`src/sse/` is app-side glue; `open-sse/` is the provider-agnostic engine
(also usable standalone). Be conscious of that boundary when editing.

### Translator engine (`open-sse/translator/`)

- Pivots through **OpenAI as the intermediate format**. A translator registered on an
  exact `source:target` pair (e.g. `claude:kiro`) runs as a **direct route**,
  skipping the lossy double-hop. Prefer direct routes for fragile pairs
  (thinking blocks, tool ids, non-base64 images, `is_error`).
- Translators **self-register** via `register(from, to, reqFn, resFn)` as a module
  side effect — a new translator file **must** be registered in
  `open-sse/translator/index.rs` or it never runs.
- Never hardcode role/block/model strings — use constants in
  `open-sse/translator/schema/` and `open-sse/config/`. Config-driven and DRY is the rule here.

### Provider registry (`open-sse/providers/registry/*`)

- One file per provider. `providers/registry/index.rs` is a **generated** static
  import list — regenerate it, don't hand-edit.
- Add a provider: copy the upstream `REGISTRY_TEMPLATE`, add models to the model
  data. Add an executor only for non-OpenAI-compatible upstreams.

### Persistence

Primary state is SQLite via SQLx at `$DATA_DIR/db/data.sqlite`
(default `~/.9router-rs`; resolution in `src/lib/db/paths.rs` + `src/lib/dataDir.rs`).
Schema v2, 11 tables — see the "Database" section in `PLAN.md`:

- Table/column/index names are **exactly** as upstream (`providerConnections`,
  `authType`, `createdAt` stay camelCase — those are SQLite column names, not Rust style).
- JSON columns (`data`, `models`, `value`, `tokens`, `meta`) stay TEXT holding JSON
  strings with the same key names. In Rust: `serde_json::Value`.
- `src/lib/localDb.rs` is a compat shim re-exporting `src/lib/db/index.rs`.
  In Rust, use `crate::...db...` modules following the upstream file pattern.
  Per-entity logic lives in `src/lib/db/repos/*`.
- Data in `~/.9router` is **not** read automatically. To use an old DB, point
  `DATA_DIR` at that folder. Legacy JSON files (`db.json`, `usage.json`,
  `disabledModels.json`, `request-details.json`) inside `DATA_DIR` are still
  imported on first migration (see `src/lib/db/migrate.rs`).
- `src/lib/usageDb.rs` is currently a stub (7 lines) — don't assume
  `usage.json`/`log.txt` are written by the Rust runtime without checking the code.

### RTK token saver (`open-sse/rtk/`)

Pre-translate hooks that compress `tool_result` content in place to cut tokens.
**Fail-open**: any error returns null and leaves the body untouched — never throw
out of these hooks. Skips `is_error`/`status:"error"` results to preserve error traces.

## Conventions & gotchas

- Rust (backend + cli) and JavaScript/Vue (frontend `src/`). Frontend: Vue 3 SFCs,
  locations 1:1 with the upstream React components in `src/app/`, Pinia state,
  `@` alias → `src/` (in `vite.config.js`).
- **Porting 1:1, not a rewrite:** file names, function names, DB columns, JSON keys,
  and logic order follow the upstream 9Router files. Differences only where the
  language forces them. If you find an upstream bug, port it as-is first and note
  it — don't silently "fix" it into a new structure. Details: `PLAN.md`.
- Static frontend `vue-dist/` is served from disk via `ServeDir` (SPA fallback
  handled in `src/proxy.rs`). The folder is resolved from `FRONTEND_DIR`, then
  `vue-dist/`, `crates/frontend/dist/`, `dist/`. Ship `vue-dist/` alongside the
  binary (Dockerfile and the CLI package already copy it).
- The main router is `src/proxy.rs`. Unregistered `/api/*` routes return JSON
  404 `not_found` (never the SPA); unimplemented gateway `/v1/{*path}` routes
  return JSON 501 `not_implemented`. Both are explicit — never a blank page.
- `custom-server.rs` at the repo root is a stub port of upstream `custom-server.js`;
  the real header-stripping behavior lives in `src/proxy.rs` (see below). Don't move
  logic back into the stub without checking `proxy.rs`.
- **Header security:** `src/proxy.rs` strips `x-forwarded-for`/`x-real-ip`/
  `x-9r-real-ip`/`x-9r-peer-token`/`x-9r-via-proxy` from clients; forwarding headers
  are trusted only from a loopback reverse proxy. Client IP is derived from the
  TCP socket. **Preserve this** when touching request/IP/rate-limit code.
- Sensitive env: `JWT_SECRET` (session cookie), `INITIAL_PASSWORD` (default `123456` —
  must override), `API_KEY_SECRET`, `MACHINE_ID_SALT`, `DATA_DIR`.
  Full env contract in `.env.example` and the env table in `docs/ARCHITECTURE.md`.
- Binary/protobuf upstreams (Kiro EventStream, Cursor protobuf, CommandCode NDJSON)
  don't round-trip through OpenAI — handled inside their own executors, not the translator.
- **Security-first on PRs:** security is the top priority when reviewing or creating
  PRs. Audit authentication, credential/token storage, header manipulation
  (`X-Forwarded-For`), and SSRF risks before functional logic. Always include
  explicit security warnings when reporting a PR review or change to the user.
- Versioning: root and `cli/` are versioned independently; changes are logged in
  `CHANGELOG.md`. Commit style is Conventional Commits (`fix(translator): …`, `feat(...)`).
