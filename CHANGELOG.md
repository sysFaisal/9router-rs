# Changelog — 9router-rs

All notable changes to this project. The root (`Cargo.toml`) and `cli/`
(`cli/Cargo.toml`) versions are tracked independently but currently match:
**0.5.123**. The frontend in `package.json` carries its own version (0.1.0).

## Unreleased

- **Performance:**
  - Reused a shared pooled `reqwest::Client` (`shared_http_client`, 60s idle
    keep-alive) in `BaseExecutor`, `v1beta` Gemini native route, and
    `mitm/handlers/base` instead of creating a new `reqwest::Client::new()` per
    request.
  - Added a 5s per-DB-file in-memory cache to `settingsRepo::get_settings`
    (updated/invalidated on `update_settings`, `import_db`, and legacy import)
    and collapsed the duplicate `get_settings` call on nested combos in
    `src/sse/handlers/chat.rs`.
  - Replaced `Mutex<Option<HashMap<String, _>>>` translator registries with
    `RwLock<Vec<(String, String, _)>>` for lock-free concurrent reads and
    zero-allocation per-chunk SSE lookups.
  - Offloaded `requestLogger` JSON serialization and file I/O to a background
    thread and ran session directory creation via `spawn_blocking`.
  - Raised `proxyFetch::DEFAULT_KEEPALIVE_TIMEOUT_MS` from 4s to 60s so
    upstream LLM TLS sessions stay warm between turns.
- **Tests & translator bugfix:** wired all 8 translator behavioural tests from
  upstream `tests/translator/*.test.js` into
  `open-sse/translator/behavioural_tests.rs` (run via
  `cargo test --bin 9router-rs behavioural_tests`). This immediately caught a
  real bug in `open-sse/translator/concerns/toolCall.rs`:
  `should_default_claude_tool_type` read top-level `def.get("quirks")` instead
  of `transport.quirks`, silently returning `false` for `minimax` and
  `minimax-cn`; it now reuses `provider_quirk_bool`. Also isolated temp-DB unit
  tests (`connectionsRepo`, `requestDetailsRepo`, `usage/stream`) by calling
  `sync_schema_from_tables` directly instead of sharing the global `MIGRATED`
  flag.
- **Security & proxy:** replaced `CorsLayer::permissive()` in `src/proxy.rs`
  with an origin policy defaulting to loopback hosts and configurable via
  `CORS_ALLOWED_ORIGINS` (`*` disables credentials). Removed the unused
  `GUARD_DB` / `spawn_blocking` nested-runtime hooks from `init_dashboard_guard`
  (all live requests already use async `proxy_with_db`).
- **Gateway cancellation:** forwarded `req.abort` (`CancellationToken`) into
  `MimoFreeExecutor` (`bootstrap_jwt_with_abort` and chat fetch/retry) so client
  disconnects abort in-flight MiMo requests instead of retrying.
- **Cleanup & docs:** removed 182 unused `data-stub="route"` `.vue` files under
  `src/app/api/`, renamed all 87 `stub_*` module declarations in `src/main.rs`
  (484 references across 111 files) to drop the obsolete `stub_` prefix, pruned
  the merged `perf/release-fast-incremental` worktree and branch, and synced
  docs (`PLAN.md`, `CLAUDE.md`, `docs/ARCHITECTURE.md`, `README.md`,
  `tests/README.md`, `tests/harness/README.md`) to schema v5 and disk-served
  `vue-dist/`.
- **Usage DB:** the `lastUsed` overlay in `getUsageStats` now aggregates in SQL
  (`GROUP BY …, MAX(timestamp)`) instead of pulling every row of the period and
  comparing in Rust — 5.373 rows became 44 on a 7-day window with identical
  output (verified against the raw scan for all four groupings). SQLite pool is
  now 2 connections instead of 1 so dashboard queries stop queueing behind
  gateway writes (WAL allows concurrent readers; `cache_size` 64MB applies per
  connection, so the cache ceiling doubles to 128MB).
- **Per-model quotas:** enforce the cap on resolved combo/fusion members and
  capacity-adapter models (was skipped when a request entered through a combo),
  and on search/fetch provider-as-model routes. Matching is now
  provider-aware (`provider/model` limits no longer aggregate or block the same
  model id from another provider; bare model names stay model-wide), and alias
  entries are resolved to the same provider/model ids stored in `usageHistory`.
  `/api/keys` computes all per-model statuses in one grouped query per reset
  period instead of one query per entry. UI amount parsing now accepts both
  `1.500,5` and `1,500.5` instead of turning `1.5` into `15`; schema version
  bumped to 3 so the pre-migration backup runs.
- **Gateway:** the live translated stream (`/v1/messages`, `/v1/responses`) now
  frames events with `format_sse` instead of a bare `data:` line: Claude gets
  `event: <type>`, Responses gets `event: <name>` + unwrapped payload (the
  translator's `{event,data}` wrapper no longer leaks into `data:`, which made
  Codex CLI fail with `stream closed before response.completed`). `[DONE]` is
  dropped for non-OpenAI clients, and a null-chunk flush emits `message_stop` /
  `response.completed` when upstream never sends `finish_reason`. Streaming
  clients also now get SSE frames when a provider ignores `stream:true` and
  returns one JSON body (previously an empty stream → Claude Code "Streaming
  response ended before any complete data was received").
- **Gateway:** SSE streams now send a `: keepalive` comment when the upstream is
  idle (`SSE_KEEPALIVE_INTERVAL_MS`, default 15s), so proxies/tunnels in front
  (Cloudflare, nginx) stop treating a thinking model as a dead stream; stream
  responses also set `X-Accel-Buffering: no` and `Cache-Control: no-cache`.
  The passthrough path (`source_format == target_format`) gets the same
  heartbeat instead of forwarding raw chunks, so same-format providers are no
  longer the only streams a proxy can still cut mid-thinking.
- **Logging:** console timestamps follow the server local time zone instead of
  UTC: the tracing timer is now `ChronoLocal` (was `SystemTime`) and the MITM
  logger formats `HH:MM:SS` with `chrono::Local` (was hardcoded UTC). Dashboard
  chart labels, usage day keys and API-key limit reset windows already derive
  from `chrono::Local`, so one `TZ` setting now covers all of them.
- **Gateway:** normalize wrapped Responses SSE frames in passthrough
  (`{"event":…,"data":…}` → `event: <name>` + `data: <json>`), so clients that
  only accept that framing (Codex CLI/desktop) no longer stop at
  `response.created` and retry. Reuses `format_sse`; fail-open for other frames.
  Also classify `codex_exec`/`codex_cli_rs` UAs as native Responses clients.
- **Gateway:** non-streaming `/v1/messages` now routes through
  `handle_non_streaming_response`, returning one Message object instead of a
  JSON array of SSE events (Claude Code "body is JSON but not a Message").
- **Gateway:** add missing Next.js rewrite parity — `/v1/v1/:path*` and `/v1/v1`
  alias `/v1/*` (upstream #1529/#1572), plus bare `/responses`, `/systemone`
  and `/codex/:path*` aliases. Claude Code appends `/v1/messages` to
  `ANTHROPIC_BASE_URL`, and the dashboard writes that URL with a `/v1` suffix,
  so requests arrive as `/v1/v1/messages` and used to hit the 501 catchall.
- **Build:** `scripts/build-alpine-arm64.sh` builds the aarch64 Alpine (musl)
  release binary using a project-local cross GCC in `.toolchains/`
  (gitignored); `[profile.release]` now uses `incremental = true` for faster
  rebuilds.
- Documentation rewritten in English for 9router-rs: Rust + Axum backend,
  Vue 3 frontend, SQLite via SQLx, and `vue-dist/` served from disk via
  `ServeDir` (previously embedded with `rust-embed`).
  README, architecture, agent guide, Docker, tests, skills, and CLI docs now
  match the current code (port 20228, default data dir `~/.9router-rs`).

## 0.5.123 (current)

- **Backend:** Rust/Axum in `src/` + `open-sse/` — `/v1/*` gateway, `/api/*`
  management API, OpenAI-pivot translator, per-provider executors,
  combo + account fallback, RTK token saver (fail-open).
- **Frontend:** Vue 3 + Vite + Pinia + Tailwind in `src/app/`; the `vue-dist/`
  build is served from the Rust binary itself.
- **Database:** SQLite (SQLx), schema v2 at `$DATA_DIR/db/data.sqlite`,
  additive migrations only.
- **CLI:** Rust launcher in `cli/` (`connect`, `show`, `xai video` run
  without a local server).

## Rename

- Renamed from `9road` to **9router-rs** across the whole tree: Cargo packages
  `router9-rs` / `router9-rs-cli` (Cargo forbids names starting with a digit),
  binaries `9router-rs`, data dir `~/.9router-rs`, npm name, Docker
  image/service, and the `skills/9router-rs/` folder.
- Deliberately kept as wire contracts (not branding): the
  `x-9router-token-saver` header and the `sk_9router` placeholder key.

## Upstream heritage

This repo is a 1:1 port of 9Router (Next.js + JavaScript). Provider logic,
message formats, and features carried over from upstream are tracked through
the code and tests in this repo. For pre-port upstream release history, see
the upstream 9Router changelog — don't read old entries here as 9router-rs releases.
