# Test harness

Rust test harness for the two most stable behaviour areas ported from 9Router:
the provider registry and the translator. One integration-test crate:

- `tests/harness.rs` — crate root; declares the `registry` and `translator`
  submodules with `#[path]` (files in `tests/harness/` are not separate test targets).
- `tests/harness/registry.rs` — registry invariants (unique ids/aliases,
  non-empty static models for `llm` providers, no duplicate model ids).
  Logic rewritten from upstream `tests/__baseline__/verify-providers.mjs` +
  `verify-alias.mjs`, applied to `fixtures/registry.json`.
- `tests/harness/translator.rs` — fixture-contract tests over request bodies
  lifted from upstream `tests/translator/*.test.js`, plus behavioural tests
  that stay `#[ignore]`d until the Rust translator is fully wired.
- `fixtures/registry.json` — id/alias/models/serviceKinds extracted from the
  upstream provider registry. Regenerate with the fixture generator in this folder.

## Running

```bash
cargo test --test harness
```

Only that target is supported. A plain `cargo test` also compiles the binary and
the remaining `tests/**/*.test.rs` mirror stubs, which are not wired as test
targets yet (see `tests/README.md`).

## Baseline

Upstream 9Router suite: ~938 pass / ~64 fail across 520 `*.test.js` files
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
- Two fixture model entries have `id: null`: grok-cli index 0
  (`id: GROK_CLI_MODEL`, a non-literal constant the extractor cannot resolve)
  and codex index 35 (extractor artifact at the end of the `models` block in
  codex.js). Both are skipped by the duplicate test with that reason;
  neither is faked.

## Ignored (translator behaviour)

The standalone `harness` integration-test crate cannot import the binary-only
`router9-rs` translator module directly. The 8 behavioural translator tests are
actively wired and run inside the binary unit-test target in
`open-sse/translator/behavioural_tests.rs` (`cargo test --bin 9router-rs behavioural_tests`).
The passing fixture tests in `tests/harness/translator.rs` pin the source
request bodies themselves (valid JSON, tool-id pairing).
