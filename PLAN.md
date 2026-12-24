# 9router-rs — Development Plan

## Status

- Stack: **Rust + Axum + SQLx/SQLite + Vue 3 + Vite**. npm is only for building/developing
  the frontend; the Rust binary needs no Node. See `TECH_STACK.md`.
- Folder structure 1:1 with upstream 9Router (Next.js + JS). Frontend `vue-dist/`
  is served from disk by the Axum server via `ServeDir` (`src/proxy.rs`).
- Already ported: most of the `src/` backend (including the `src/proxy.rs` router),
  all of `open-sse/`, and the Rust `cli/` launcher.
  The Vue frontend lives in `src/app/`; a few small JS files remain
  (`src/main.js`, router, constants, i18n) as part of the Vue app.
- Port: **20228**. UI + Tailwind/CSS taken wholesale from upstream 9Router.

## Principles

1. **One agent = one owner folder.** Never two agents editing the same folder.
2. **Contract first, parallelism second.** The scaffold (Phase 0) is done before parallel work.
3. **Porting 1:1, not a rewrite.** File names, functions, DB columns, JSON keys, and
   logic order follow the upstream 9Router files. Differences only where the language
   forces them (JS `async/await` → Rust `async fn`, React hooks → Vue `ref`/`computed`,
   `fetch` → `reqwest`). Do not "fix" the architecture or simplify logic without
   explicit approval. Upstream bugs are ported as-is first, then noted.
4. **Every agent reads** `TECH_STACK.md` + `CLAUDE.md` + `docs/ARCHITECTURE.md`
   (+ `open-sse/AGENTS.md` when touching `open-sse/`) before starting.

## Non-negotiable conventions

| Topic | Rule |
|---|---|
| Port | **20228** everywhere (`PORT=20228`, `BASE_URL=http://localhost:20228`), so it can run side by side with 9Router. |
| DB | SQLite via SQLx, DB at `$DATA_DIR/db/data.sqlite`. Schema v5, 11 tables. Additive migrations only, never destructive. Details below. |
| Old data | 9router-rs does **not** read `~/.9router` automatically. To use an old 9Router DB, point `DATA_DIR` at that folder. Schema + JSON formats are preserved 1:1 so old files stay readable. |
| Code 1:1 | File/function/column/JSON-key/logic-order names follow upstream. Only language-forced differences. |
| Frontend | Vue 3 SFCs, 1:1 locations. Pinia state (replacing upstream Zustand stores). Tailwind classes identical — **no redesign**. |
| CSS | Upstream `src/app/globals.css` used wholesale, imported from the Vue entry (`src/main.js`). Brand orange `#e56a4a` token preserved. |
| Router | All routes registered in `src/proxy.rs`. Unregistered `/api/*` → JSON 404; unimplemented `/v1/{*path}` → JSON 501. Never fall back to the SPA for `/api/*`. |
| CLI | `cli/` is a Rust launcher (`router9-rs-cli`). Contract: default port 20228, default data dir `~/.9router-rs`. |

## Database

Source of truth: `src/lib/db/schema.rs` (`SCHEMA_VERSION = 5`), copied from
the upstream schema.js with additive indexes/columns.

Hard rules for anyone touching `src/lib/db/`:

1. **Table, column, type, and index names exactly as in `TABLES`** in `schema.rs`:
   `_meta`, `settings`, `providerConnections`, `providerNodes`, `proxyPools`,
   `apiKeys`, `combos`, `kv`, `usageHistory`, `usageDaily`, `requestDetails`.
   Never snake_case the columns (`providerConnections`, `authType`, `createdAt`,
   `isActive` stay camelCase — those are SQLite column names, not Rust style).
2. **`_meta` unchanged:** `schemaVersion`, `backupSchemaVersion`, `appVersion`,
   `totalRequestsLifetime`. No new `_meta` keys with new meanings.
3. **JSON columns** (`data`, `models`, `value`, `tokens`, `meta`) stay TEXT holding
   JSON strings with identical key names (`providerConnections.data`, etc.).
   In Rust, read/write with `serde_json::Value`.
4. **File location:** `$DATA_DIR/db/data.sqlite` (default `~/.9router-rs`), backups in
   `$DATA_DIR/db/backups/`. `DATA_DIR` resolution in `src/lib/db/paths.rs` +
   `src/lib/dataDir.rs`: env wins; Unix paths ignored on Windows; unwritable →
   fall back to default. **No automatic reads from `~/.9router`.**
5. **Additive migration:** `CREATE TABLE IF NOT EXISTS` + add missing columns
   (`src/lib/db/migrate.rs`), never `DROP`/rename. Schema backups are taken before
   version bumps. Legacy JSON files inside `DATA_DIR` (`db.json`, `usage.json`,
   `disabledModels.json`, `request-details.json`) are imported on first migration;
   originals are kept.
6. **Forbidden:** new ORM/entities, helper tables with new names, new snake_case
   columns, destructive migrations on user DBs.

Verification criteria (Agent A must run these):
- Open a copy of an old 9Router DB with `DATA_DIR` pointing at its data folder →
  all tables readable, `providerConnections` intact.
- Write one new connection via 9router-rs → read it back; JSON format identical to upstream.
- `sqlite3 data.sqlite .schema` before/after running 9router-rs must be identical.

## Phases (completed)

| Phase | Contents | Status |
|---|---|---|
| 0 | Scaffold: `Cargo.toml`, `package.json`, `vite.config.js`, `index.html`, `src/main.rs`, `src/proxy.rs`, `src/main.js` | Done |
| 1A | DB layer `src/lib/db/**` (`schema.rs`, `paths.rs`, `driver.rs`, `migrate.rs`, `repos/*`) | Done (1:1 port, verification above) |
| 1B | Dashboard auth `src/lib/auth/**` + `src/app/api/auth/**` (JWT cookie from `JWT_SECRET`) | Progressively done — check `src/proxy.rs` for live routes |
| 2 | Vue + Tailwind frontend shell (layout, router, base components, Pinia stores) | Progressively done |
| 3 | Core gateway `src/app/api/v1/**` + `src/sse/**` + `open-sse/handlers/**` (streaming, never buffered) | Routes registered in `proxy.rs`; other `/v1/{*path}` → 501 |
| 4 | Provider engine `open-sse/**`: registry, executors (`default.rs` first, specials later), OpenAI-pivot translator | Progressively done |
| 5 | Provider OAuth `src/lib/oauth/**`: gemini-cli (authorization_code), opencode-console & kiro (device_code) | Progressively done |
| 6 | Dashboard features per area (overview/usage, providers, combos/keys/settings, cli-tools/mitm/basic-chat, quota/token-saver/…) | Per area, in parallel |
| 7 | Extras: tunnel, headroom, pxpipe, mcp, updater, MITM, test port | Ongoing — active tests: `cargo test --test harness` |

## Execution order (parallel agents)

```text
Phase 0 ──┬─▶ Phase 1A DB         ──┐
          ├─▶ Phase 1B Auth       ──┼─▶ Phase 3 Gateway ─▶ Phase 4 Providers
          ├─▶ Phase 2 Frontend    ──┘
          └─▶ Phase 5 OAuth (after Phase 1A)
                                     Phase 6 Dashboard (parallel per area)
                                     Phase 7 Extras
```

| Block | Owner folder |
|---|---|
| 0 | root (`Cargo.toml`, `package.json`, `vite.config.js`, `index.html`, `src/main.rs`, `src/proxy.rs`, `src/main.js`) |
| 1A | `src/lib/db/**` |
| 1B | `src/lib/auth/**`, `src/app/api/auth/**` |
| 2 | `src/app/layout.vue`, `src/app/(dashboard)/layout.vue`, `src/app/page.vue`, `src/app/login/page.vue`, `src/shared/components/**`, `src/store/**` |
| 3 | `src/app/api/v1/**`, `src/sse/**`, `open-sse/handlers/**` |
| 4 | `open-sse/**` except `handlers/` |
| 5 | `src/lib/oauth/**`, `src/app/api/oauth/**` |
| 6 | per dashboard area + its companion API |
| 7 | `src/lib/tunnel/**`, `headroom/**`, `pxpipe/**`, `mcp/**`, `updater/**`, `src/mitm/**`, `tests/**` |

Shared contract lives only in `src/proxy.rs` (router) + `src/main.rs` (AppState).
Changing the `AppState` signature needs coordination across all agents.

## Batch execution pattern

- **One worktree + one branch per worker.** Owner folders never change,
  no file collisions, per-worker commit/push stays.
- **One shared `CARGO_TARGET_DIR`** for all worktrees in a batch
  (e.g. `/data/tmp/opencode/9router-rs-target`). Workers never run `cargo` without
  that env. Never `cargo clean` (it wipes the shared target) and never kill
  another worker's cargo process.
- **One big reviewer per batch**, not one per worker. After all workers finish,
  a single reviewer checks every diff against owner folders + upstream JS,
  then the coordinator merges and wires the tree root (`src/main.rs`) once on `main`.
- **Delete worktrees right after merge.** Branches are kept; merged-but-not-deleted
  batch worktrees are the main storage leak.

## Rules for every agent

- **Never edit another agent's folder.** If you need something outside your owner
  area, note it in the PR/commit message — don't edit silently.
- **Verify each block:** `cargo build` + `npm run build` green before reporting done.
  `/v1/*` must stream — never buffer fully.
- **Security first:** auth, token storage, `X-Forwarded-For` handling, SSRF.
  `src/proxy.rs` strips client forwarding headers and trusts only a loopback
  reverse proxy (ported from upstream `custom-server.js`) — don't remove it.
- **Never redesign the UI.** Take Tailwind classes + `globals.css` from 9Router as-is.
- **Port 1:1:** keep `//! port from 9router …` header comments. Function names, DB
  columns, JSON keys, and step order follow upstream.
- **Port 20228** in new code. Old copied files mentioning other ports are ignored —
  the active value is env `PORT` + the default in `src/main.rs` = 20228.

## Intentionally not done

- `gitbook/` — a separate Next.js site, not part of the app (not mirrored).
- WASM — rejected, see `TECH_STACK.md`.
- A separate frontend service for auth — rejected; auth lives in Rust via `reqwest`.
- Automatic `~/.9router` reads — rejected; use explicit `DATA_DIR` for old DBs.
