# Translation layer tests

Tests for `open-sse/translator/`. Goals: (1) data-driven coverage of every
provider/model, (2) expose bugs caused by using OpenAI as the intermediate format.

> **Status note:** the structure map and bug list below come from upstream
> 9Router (`open-sse/translator/**/*.js` + the vitest suite). In 9router-rs the
> files are Rust (`.rs`), and the active test runner is
> `cargo test --test harness` (see `tests/README.md`). Use this document as a
> case-mapping reference, not as runnable commands.

## 1. Translation layer structure (`open-sse/translator/`)

The pipeline uses **OpenAI as the intermediate format**:

- Request: `source → openai → target` (`translate_request`)
- Response (SSE chunk): `target → openai → source` (`translate_response`)
- If `source === target` → translation is skipped (passthrough).

Components:

- `index.rs` — `translate_request` / `translate_response` /
  `register(from, to, request_fn, response_fn)` / registry.
- `formats.rs` — `FORMATS` enum (openai, claude, gemini, gemini-cli,
  openai-responses, antigravity, kiro, cursor, commandcode, ollama, vertex).
- `request/<from>-to-<to>.rs` — one-way request translation.
- `response/<from>-to-<to>.rs` — one-way SSE response translation.
- `schema/` — pure-data enums (no logic): `roles.rs` (ROLE, GEMINI_ROLE),
  `blocks.rs` (OPENAI_BLOCK, CLAUDE_BLOCK, RESPONSES_ITEM, valid-type lists),
  `finishReasons.rs` (OPENAI_FINISH, CLAUDE_STOP, GEMINI_FINISH),
  `defaults.rs` (MODEL_FALLBACK, DEFAULT_IMAGE_MIME).
- `concerns/` — cross-format translation **logic**: `chunk.rs`, `usage.rs`,
  `reasoning.rs`, `thinking.rs` (effort↔budget/level), `toolCall.rs`,
  `finishReason.rs` (mapping fns), `image.rs`, `json.rs`.
- `formats/` — per-format logic: `openai.rs` (filter_to_openai_format),
  `claude.rs`, `gemini.rs`, `responsesApi.rs`, `maxTokens.rs`.

**OpenAI-bridge pitfalls** (source of most bugs): going through OpenAI easily
loses `thinking`/`reasoning`, image URLs (non-base64), `input_audio`, and
`is_error`; tool `id`/`index` become unstable (parallel tool calls),
non-text system blocks, and `tool_choice:"none"`.

## 2. Upstream test layout

| File | Role |
|---|---|
| `matrix.js` | Reads `PROVIDER_MODELS` → builds matrix (alias, model, targetFormat, strip, upstreamId). DRY core. |
| `registerAll.js` | Imports every translator to run `register()` side effects. **Required** (see §5). |
| `coverage-all-models.test.js` | Tier 1: every model translates without throwing; strip applied correctly. |
| `format-roundtrip.test.js` | Tier 2: tool id/system/parallel survive the bridge. |
| `bugs-openai-bridge.test.js` | Exposes concrete bugs (with source file:line). |

In 9router-rs these cases map to fixtures + assertions in
`tests/harness/translator.rs`; cases whose behaviour isn't wired yet are `#[ignore]`d.

## 3. Running

Active in 9router-rs:

```bash
cargo test --test harness
```

Upstream commands (for case mapping only — **not** how to run tests in this repo):

```bash
npx vitest run --config tests/vitest.config.js "tests/translator/"
RUN_REAL=1 npx vitest run --config tests/vitest.config.js "tests/translator/real/"
```

Upstream `real/` tests call live providers using credentials from the local DB.
In 9router-rs, never run live calls without explicit credentials; treat
account/quota errors (401/402/403/429) as credential issues, not test failures.

## 4. New provider → tests cover it automatically (upstream)

Upstream: add a key to `PROVIDER_MODELS` (`open-sse/config/providerModels.js`)
plus its config in `open-sse/config/providers.js` → `coverage-all-models.test.js`
runs automatically for the new models with no test edits; `matrix.js` reads
config directly.

In 9router-rs: follow the same pattern in the Rust registry data — add the
provider definition under `open-sse/providers/registry/` and let the registry
harness check the invariants. Only add a dedicated test when a provider has a
special format that doesn't round-trip cleanly (see §7).

## 5. Why `registerAll` was required (upstream)

Upstream `translator/index.js` used `require(...)` to lazy-load translators.
Under vitest/ESM, `require` **silently no-ops** → empty registry →
`translateRequest` skips the translation step → **false pass** (data is lost
but the test goes green by mistake).

Rust equivalent: a new translator file must be registered in
`open-sse/translator/index.rs`, or it never runs (see conventions in
`open-sse/AGENTS.md`).

## 6. Bug-exposure convention — `it.fails` (upstream)

- A bug confirmed in the app but NOT yet fixed → use `it.fails(...)`.
- `it.fails` **passes while the app still has the bug**, **turns red once the
  bug is fixed** → a reminder to update the test (switch `it.fails` → `it` and
  confirm correct behavior).
- Pattern for a new bug-exposure test: real input → assert the
  "should-be-kept" behavior → wrap in `it.fails` + a comment with the source `file:line`.

In Rust, the equivalent is an `#[ignore]`d test with a reason + upstream-case
mapping (see `tests/harness/README.md`). When a bug is fixed, drop the ignore
and pin it with the upstream assertion.

## 7. Special formats to watch

- `kiro` (binary AWS EventStream), `cursor` (protobuf ConnectRPC),
  `commandcode` (NDJSON) → responses do NOT round-trip cleanly through OpenAI;
  test via their executors, not just the translator.
- Single-provider-two-formats (most fragile): `opencode-go` (minimax models →
  claude, others openai), `github` (escalates `/chat/completions` → `/responses`
  at runtime), `xiaomi-tokenplan` (claude alias).
- `gemini`/`gemini-cli`: only the LAST system message is kept → earlier system
  messages are lost.

## 8. Known bugs (upstream list, `file:line` refers to upstream `.js`)

Recorded as-is from the upstream suite. In 9router-rs, check the matching
`.rs` file before drawing conclusions.

**Claude**

| Bug | Upstream source |
|---|---|
| Claude image `source.type="url"` dropped (only base64) | `request/claude-to-openai.js:133-141` |
| `tool_result` image block → raw JSON | `request/claude-to-openai.js:155-173` |
| `tool_result.is_error` lost | `request/claude-to-openai.js:155-173` |
| `thinking`/`redacted_thinking` dropped via bridge | `request/claude-to-openai.js:128` |

**OpenAI → Claude**

| Bug | Upstream source |
|---|---|
| Always injects "You are Claude Code" system prompt | `request/openai-to-claude.js:124-134` |
| `reasoning_content` not mapped to a thinking block | `request/openai-to-claude.js:268-273` |
| `tool_choice:"none"` → `auto` | `request/openai-to-claude.js:298` |
| `input_audio` dropped | `request/openai-to-claude.js` (no audio branch) |

**Codex Responses**

| Bug | Upstream source |
|---|---|
| Empty-name function_call can leave `tool_calls: []` | `request/openai-responses.js:103` |
| `arguments` not coerced to string | `request/openai-responses.js:109-110` |
| `input_image` uses `file_id` as raw url | `request/openai-responses.js:75-77` |

**Antigravity**

| Bug | Upstream source |
|---|---|
| functionResponse + functionCall in same content → tool calls dropped | `request/antigravity-to-openai.js:177-189` |
| functionCall without id → random unstable id | `request/antigravity-to-openai.js:167` |

**Kiro**

| Bug | Upstream source |
|---|---|
| `JSON.parse(arguments)` throws on bad JSON (no try/catch) | `request/openai-to-kiro.js:214-216` |
| `max_tokens` hardcoded to 32000 | `request/openai-to-kiro.js:309` |
| Remote image → `[Image: url]` text | `request/openai-to-kiro.js:132-134` |

**Gemini / Cursor / CommandCode**

| Bug | Upstream source |
|---|---|
| Only the last system message kept | `request/openai-to-gemini.js:92-96` |
| Cursor drops image content | `request/openai-to-cursor.js:12-24` |
| Cursor `max_tokens` hardcoded to 32000 | `request/openai-to-cursor.js:179` |
| CommandCode bad JSON args → `{}` silently | `request/openai-to-commandcode.js:53-57` |
| CommandCode image → `[image omitted]` | `request/openai-to-commandcode.js:41-42` |

Fixing a bug → re-run the harness; update the matching `#[ignore]`d test into
a regular assertion and verify the correct behavior.
