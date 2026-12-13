# 9road test harness (Fase 7)

Rust test harness for the two most stable behaviour areas ported from
9router: the provider registry and the translator. It is a single
integration-test crate:

- `tests/harness.rs` — crate root; declares the `registry` and `translator`
  submodules with `#[path]` (files in `tests/harness/` are not separate
  test targets).
- `tests/harness/registry.rs` — registry invariants (unique ids/aliases,
  non-empty static models for `llm` providers, no duplicate model ids).
  Logic rewritten from 9router `tests/__baseline__/verify-providers.mjs` +
  `verify-alias.mjs`, applied to `fixtures/registry.json`.
- `tests/harness/translator.rs` — fixture-contract tests over request
  bodies lifted from 9router `tests/translator/*.test.js`, plus
  behavioural tests that stay `#[ignore]`d until the Rust translator lands.
- `fixtures/registry.json` — id/alias/models/serviceKinds extracted from
  9router `open-sse/providers/registry/*.js` (154 entries).
  Regenerate with `node tests/harness/gen-registry-fixture.mjs`.

## Running

```bash
cargo test --test harness
```

Only that target — the plain `cargo test` also compiles the binary and the
remaining `tests/**/*.test.rs` mirror stubs, which are not wired as test
targets yet (see `tests/README.md`).

## Baseline

Upstream 9router suite: ~938 pass / ~64 fail across 520 `*.test.js` files
(26 catalogued known-fails, plus cloud-worker and live-provider tests that
cannot run here). This harness targets the stable subset only; it does not
aim for a fully green port of the upstream suite.

## Upstream data findings (registry)

Asserted against the real upstream data; kept visible, not silently fixed:

- `mimo-free` declares alias `mmf` while a separate hidden provider has id
  `mmf` (both `hidden: true` upstream, so routing never resolves them).
  The collision test only flags it when a side is visible.
- `gemini` declares some model ids twice (`gemini-2.5-pro` etc.) — once as
  chat, once with `kind: "stt"`. The duplicate test keys on `(id, kind)`.
  The fixture also carries `gemini-2.5-flash-lite` on both lanes; that is
  how the extraction landed in the fixture, not a claim that upstream
  declares that exact pair.
- Two fixture model entries have `id: null`: grok-cli index 0
  (`id: GROK_CLI_MODEL`, a non-literal constant the extractor cannot
  resolve) and codex index 35 (extractor artifact at the end of the
  `models` block in codex.js). Both are skipped by the duplicate test
  with that reason; neither is faked.

## Ignored (translator behaviour)

Every behavioural translator test is ignored with a written reason, because
`open-sse/translator/**` is still all `ponytail:` stubs — there is no
`translateRequest` to call. The ignored tests name the upstream case each
one maps to; un-ignore them when the Rust translator is wired in, and take
the expected output from the upstream vitest assertion (never a
hand-invented expectation). The passing `*_contract` tests in
`translator.rs` pin the fixtures themselves (valid JSON, tool id pairing).
