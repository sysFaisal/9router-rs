# Architecture

_A concise map of the system. The code is the source of truth — this document explains the flow._

9router-rs is a local AI gateway: one OpenAI-compatible endpoint (`/v1/*`)
in front of many upstream providers, plus a Vue dashboard for managing it all.
The backend is Rust (Axum), storage is SQLite (SQLx), and the Vue 3 frontend
build (`vue-dist/`) is served from disk by the same server via `ServeDir`.

## System at a glance

```mermaid
flowchart LR
    CLI[CLI / IDE<br/>Claude Code, Codex, Cursor, Cline...] -->|POST /v1/*| AX[Axum<br/>src/proxy.rs]
    WEB[Browser dashboard] -->|GET / + /api/*| AX
    AX --> CORE[Gateway<br/>src/sse + open-sse]
    CORE --> PROV[Upstream providers<br/>OAuth / API key / free]
    AX --> DB[(SQLite<br/>DATA_DIR/db/data.sqlite)]
    CORE --> DB
    AX -. optional .-> CLOUD[Cloud sync]
```

| Component | Location | Role |
|---|---|---|
| Main router | `src/proxy.rs` | Registers `/v1/*`, `/api/*`, SPA fallback. Strips client forwarding headers. |
| Static frontend | `vue-dist/` (served by `src/proxy.rs`) | Serves the built SPA from disk (`.br` > `.gz` > raw), SPA fallback for extensionless paths. Folder picked from `FRONTEND_DIR` or standard locations. |
| Server entry | `src/main.rs` | Reads `PORT` (default 20228), opens the SQLite pool, wires every module tree. |
| App chat handler | `src/sse/handlers/chat.rs` | Parses requests, expands combos, runs the account-selection loop. |
| Gateway core | `open-sse/handlers/chatCore.rs` | Format detection, translation, executor dispatch, retry/refresh, stream setup. |
| Executors | `open-sse/executors/` | Per-provider upstream calls. `default.rs` covers OpenAI-compatible providers. |
| Translator | `open-sse/translator/` | Client format ↔ provider format, pivoting through OpenAI. |
| Provider registry | `open-sse/providers/registry/` | One file per provider; `index.rs` is generated. |
| Database | `src/lib/db/` | Schema, additive migrations, one repo per entity. |
| Dashboard auth | `src/lib/auth/`, `src/app/api/auth/` | JWT session cookie from `JWT_SECRET`. |
| Provider OAuth | `src/lib/oauth/` | Provider login (authorization_code / device_code); tokens stored in `providerConnections.data`. |
| RTK token saver | `open-sse/rtk/` | Compresses `tool_result` before translation. Always fail-open. |
| CLI launcher | `cli/` | Separate Rust binary: finds the server, starts it, opens the browser. |

## Request lifecycle — `/v1/chat/completions`

```text
Client → POST /v1/chat/completions                 (src/proxy.rs)
  → src/sse/handlers/chat.rs                       parse model/combo, pick account
  → open-sse/handlers/chatCore.rs                  detect source format
       → RTK for cursor (pre-translate, cursor only)
       → translator: client format → provider format
       → RTK + other savers (post-translate, fail-open)
       → executors/index.rs get_executor(provider) → execute()
            → upstream (SSE streamed through, never fully buffered)
            → 401/403: refreshCredentials(), then one retry in chatCore
       → translator: provider chunks → client format
  → SSE/JSON to client + usage recorded
```

Registered gateway routes in `src/proxy.rs`: `chat/completions`, `messages`,
`messages/count_tokens`, `responses`, `responses/compact`, `embeddings`,
`images/generations`, `videos/*`, `audio/speech|transcriptions|voices`, `search`,
`web/fetch`, `systemone`, `models` (plus `/v1beta/models`). Unimplemented
`/v1/{*path}` routes return **501 JSON** `not_implemented`.

## Combo & account fallback

```text
model = combo? ──yes──▶ ordered combo model list
      │
      └─no──▶ single model
                  │
             pick active account for provider
                  │
             execute upstream
                  │
        success? ──yes──▶ done
                  │ no
        fallback-eligible? ──no──▶ return error
                  │ yes
        account cooldown → another account of this provider?
                  │ none left
        next model in combo? ──no──▶ exhausted, return error
```

Decisions follow `open-sse/services/accountFallback.rs`
(HTTP status codes + error-message heuristics).

## Database

- **File:** `$DATA_DIR/db/data.sqlite` (default `~/.9router-rs`;
  Windows: `%APPDATA%\9router-rs`). Resolution lives in
  `src/lib/db/paths.rs` and `src/lib/dataDir.rs`: `DATA_DIR` env wins;
  Unix paths are ignored on Windows; unwritable dirs fall back to the default.
- **No automatic reads from `~/.9router`.** To reuse an old 9Router database,
  point `DATA_DIR` at that data folder — schema and JSON formats are preserved 1:1.
- **Schema v5, 11 tables:** `_meta`, `settings`, `providerConnections`,
  `providerNodes`, `proxyPools`, `apiKeys`, `combos`, `kv`,
  `usageHistory`, `usageDaily`, `requestDetails`.
- Table/column/index names stay camelCase exactly as upstream (they are SQLite
  column names, not Rust style). JSON columns (`data`, `models`, `value`,
  `tokens`, `meta`) remain TEXT holding JSON strings, handled via `serde_json::Value`.
- Migrations are additive (`CREATE TABLE IF NOT EXISTS` + add missing columns),
  never rename/drop. A schema backup is taken before version bumps.
- On first migration, legacy JSON files inside `DATA_DIR` are imported:
  `db.json`, `usage.json`, `disabledModels.json`, `request-details.json`
  (see `src/lib/db/migrate.rs`). Originals are kept.
- `src/lib/usageDb.rs` is currently a stub — don't assume `usage.json`/`log.txt`
  are written by the Rust runtime without checking the code.

## Management API (`/api/*`)

Handler folders under `src/app/api/`: `auth`, `providers`, `provider-nodes`,
`connections`, `oauth`, `keys`, `combos`, `models`, `pricing`, `usage`,
`settings`, `cli-tools`, `health`, `version`, `init`, `shutdown`, `locale`,
`tags`, `mcp`, `headroom`, `tunnel`, `pxpipe`, `proxy-pools`,
`media-providers`, `translator`. Registered routes live in `src/proxy.rs`;
the rest return 501/404 until ported. Unregistered `/api/*` paths return
**JSON 404** `not_found` — never the SPA HTML.

## OAuth & token refresh

1. The dashboard requests a flow from `/api/oauth/...`
   (authorization_code or device_code; Kiro uses AWS SSO OIDC + client registration).
2. Tokens are stored as JSON in `providerConnections.data` (same key names as upstream).
3. On live-traffic 401/403, the executor attempts `refreshCredentials()`
   and retries (in `chatCore`). No manual re-login when refresh succeeds.

## Cloud sync (optional)

Syncs providers/combos/settings across devices via the cloud endpoint
(`BASE_URL` / `CLOUD_URL`, see `.env.example`). If sync is disabled or fails,
the local runtime keeps working — sync never blocks the gateway.

## Security

- `JWT_SECRET` signs the dashboard session cookie. `INITIAL_PASSWORD`
  (upstream default `123456`) **must be changed** before real use.
- `API_KEY_SECRET` secures the local API-key format; `MACHINE_ID_SALT` feeds the machine id.
- `src/proxy.rs` strips `x-forwarded-for`, `x-real-ip`, `x-9r-real-ip`,
  `x-9r-peer-token`, `x-9r-via-proxy` from clients. Forwarding headers are
  trusted only from a loopback reverse proxy; the client IP comes from the TCP
  socket. This behavior comes from upstream `custom-server.js`
  (`custom-server.rs` at the repo root is just a stub) — don't remove it when
  touching request/IP/rate-limit code.
- Provider tokens/API keys live in the local SQLite file — protect `DATA_DIR`
  at the filesystem level. Treat full request logs as sensitive.

## Key environment variables

| Variable | Default | Purpose |
|---|---|---|
| `PORT` | `20228` | Listen port (invalid values fall back to 20228). |
| `HOSTNAME` | all interfaces | Bind host (Docker: `0.0.0.0`). |
| `DATA_DIR` | `~/.9router-rs` | Database + runtime files. |
| `JWT_SECRET` | *(required)* | Dashboard session signing secret. |
| `INITIAL_PASSWORD` | `123456` (upstream) | First-login password; override it. |
| `API_KEY_SECRET`, `MACHINE_ID_SALT` | — | API-key / machine-id hashing secrets. |
| `BASE_URL`, `CLOUD_URL` | `http://localhost:20228`, `https://9router.com` | Cloud sync (server-side). |
| `HTTP(S)_PROXY`, `ALL_PROXY`, `NO_PROXY` | — | Outbound proxy for upstream calls (lowercase variants too). |
| `ENABLE_REQUEST_LOGS` | `false` | Full request logging (sensitive). |
| `CORS_ALLOWED_ORIGINS` | loopback only | Comma-separated allowed CORS origins (`*` enables wildcard without credentials). |
| `SEARXNG_URL` | — | Built-in unauthenticated web-search endpoint. |

Full contract: [`.env.example`](../.env.example).

## Known notes

1. Some `/v1` and `/api` routes still return 501/404 — porting proceeds module
   by module. Check `src/proxy.rs` for current status, not this document.
2. Binary upstreams don't round-trip through the translator: Kiro (AWS
   EventStream), Cursor (protobuf), and CommandCode (NDJSON) are handled
   inside their own executors.
3. `open-sse/rtk/` and Headroom mutate the request body in place and are
   **fail-open**: on error the original request is forwarded; error results
   (`is_error`) are never compressed.
4. Image/embedding/TTS/STT/video/search follow per-modality handlers in
   `open-sse/handlers/`; self-hosted providers read
   `providerSpecificData.baseUrl` per connection.
