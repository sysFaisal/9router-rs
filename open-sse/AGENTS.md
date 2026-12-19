# open-sse (Rust)

Provider-agnostic SSE engine: one OpenAI-style request → any provider
(LLM chat, image, embedding, TTS, STT, search), streamed back in the client's format.
Every file here is Rust (`.rs`); file names mirror the upstream 9Router `.js` files.

## Request lifecycle (chat)

`handlers/chatCore.rs` → `services/model.rs` `parse_model` (resolve `provider/model`)
→ **RTK for `cursor` only** (`rtk/` compresses source-format `tool_result`/`role:tool`
in place — the cursor translator rewrites those shapes, so this provider must run
**before** translate) → `translator/index.rs` `translate_request`
(client format → provider format) → **post-translate savers** (`rtk/` for every other
provider, `rtk/headroom.rs` external compress proxy, `rtk/caveman.rs`/`rtk/ponytail.rs`
system-prompt injection — all fail-open) → `executors/index.rs` `get_executor(provider)`
→ `executor.execute()` (upstream stream) → `translate_response`
(provider chunks → client format) → SSE out.

## Directory map

- `config/` — **all** constants/config (no hardcoding elsewhere).
  `providers.rs`/`registry/` (provider definitions), upstream `providerModels`
  (alias→models matrix), `runtimeConfig.rs` (timeouts, token limits), `*Constants.rs`.
- `translator/` — format conversion. `request/<from>-to-<to>.rs`,
  `response/<from>-to-<to>.rs`, `schema/` (enums: ROLE, CLAUDE_BLOCK…),
  `concerns/` (shared logic), `formats.rs` + `formats/` (per format).
  Entry/registry: `index.rs`.
- `executors/` — per-provider upstream call. `base.rs` (BaseExecutor), one file
  per special provider, `index.rs` map. `default.rs` handles OpenAI-compatible providers.
- `providers/` — registry build + `capabilities.rs` + `pricing.rs`. Entry: `index.rs` (PROVIDERS).
- `handlers/` — per-modality cores (chat/image/embedding/tts/stt/search) + sub-provider
  folders. `chatCore/` holds the streaming/non-streaming/sse-to-json handlers.
- `rtk/` — request token killer. `index.rs` compresses `tool_result` content in place
  (OpenAI/Claude/Kiro shapes); `filters/` per-tool compressors + `autodetect.rs`;
  `headroom.rs` external compress proxy; `caveman.rs` system-prompt injector.
- `transformer/` — `responsesTransformer.rs` (Chat Completions SSE → Codex Responses API SSE),
  `streamToJsonConverter.rs`.
- `shared/` — cross-provider auth/identity: `clineAuth.rs`, `machineId.rs`, `qoder/`.
- `services/` — `model.rs`, `provider.rs`, `accountFallback.rs`, `combo.rs`, `compact.rs`,
  `tokenRefresh/` + `tokenRefresh.rs`, `oauthCredentialManager.rs`, `usage/`,
  `projectId.rs`, `kiroModels.rs`/`qoderModels.rs`.
- `utils/` — streamHandler, stream, sse, error, sessionManager, claudeCloaking,
  clientDetector, proxyFetch, cursorProtobuf/cursorChecksum, ollamaTransform.

## Conventions

- Config-driven, DRY. **Never hardcode** values, models, or block/role strings —
  use `config/` + `schema/` constants. (Rust field names are snake_case; JSON keys
  and DB columns keep upstream camelCase exactly.)
- The translator pipeline pivots through OpenAI as the intermediate format.
  A translator registered on the exact `source:target` pair (e.g. `claude:kiro`)
  runs as a **direct route**, skipping the lossy double-hop.
- Translators self-register via `register(from, to, reqFn, resFn)` as a module
  side effect — new files **must** be registered in `translator/index.rs`.

## How to add

- **Provider:** copy the upstream `REGISTRY_TEMPLATE` → `providers/registry/{id}.rs`;
  add models to the model data. Generic providers need no executor
  (`default.rs` handles OpenAI-compatible APIs). `registry/index.rs` is generated —
  regenerate it, don't hand-edit; the template is excluded by design.
- **Executor** (only for non-standard upstreams): subclass `BaseExecutor`
  (override `get_base_urls`/`build_headers`/`build_url`/`execute`), register in the
  `executors/index.rs` map. `get_executor` falls back to `default.rs` when absent.
- **Translator:** add `request|response/<from>-to-<to>.rs` calling `register(...)`,
  then register it in `translator/index.rs`. Reuse `schema/` + `concerns/` —
  don't re-implement parsing.

## Pitfalls

- The OpenAI bridge is lossy (thinking, non-base64 images, tool ids, `is_error`) —
  prefer a direct route for fragile pairs.
- Special binary/protobuf formats (Kiro EventStream, Cursor protobuf, CommandCode
  NDJSON) don't round-trip through OpenAI — handle them in their executor.
- `rtk/` + `headroom.rs` mutate the request body in place and are **fail-open**:
  any error returns null and leaves the body untouched — never throw out of them.
  RTK skips error-status `tool_result` entries to preserve traces.
