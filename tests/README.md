# 9road tests

Test layout for the Rust port (PLAN.md Fase 7).

## What runs today

```bash
cargo test --test harness
```

`tests/harness.rs` is the single integration-test crate root. It declares
its submodules with `#[path]`:

- `tests/harness/registry.rs` — provider registry invariants (unique ids,
  unique aliases when present, non-empty static `models` for `llm`
  providers). Rewritten from 9router `tests/__baseline__/verify-providers.mjs`
  + `verify-alias.mjs`; data in `tests/harness/fixtures/registry.json`
  (regenerate: `node tests/harness/gen-registry-fixture.mjs`).
- `tests/harness/translator.rs` — request/response fixture contracts from
  9router `tests/translator/*.test.js`
  (`format-roundtrip`, `bugs-kiro`, `bugs-codexCli-responses`,
  `bugs-3905-deepseek-tool-type`, `golden-request`). Behavioural tests are
  `#[ignore]`d with reasons — see below.

Details, baselines, and the ignore list: `tests/harness/README.md`.

## Not wired yet (mirror stubs kept as-is)

Everything else under `tests/` is the 1:1 mirror of 9router `tests/`
(`unit/**` ~484 files, `translator/**`, `auth/**`, `__baseline__/*.rs`,
`vitest.config.rs`): `ponytail:` stubs with a single `module_name()`. They
are **not** converted yet and are not test targets — files are converted
one by one into the harness; unconverted stubs stay put.

Note: `autotests = false` in the root `Cargo.toml` keeps the mirror stubs
(including `vitest.config.rs`) from becoming test targets; a bare
`cargo test` now runs the binary's unit tests plus the `harness` target.
The supported entry point remains `cargo test --test harness` above.

## Baseline (upstream 9router)

~938 pass / ~64 fail over 520 `*.test.js` files (26 catalogued in
`tests/__baseline__/known-fails.txt`; plus the cloud worker test that
imports a missing `cloud/` dir, the timing-out xai oauth test, and live
`*.real.test.js` provider calls). The Rust harness covers the stable
registry + translator subset only — a fully green port is not the target.

## Ignored tests

Translator behavioural tests are ignored because `open-sse/translator/**`
is still stubs (no `translateRequest` yet). Each ignored test in
`tests/harness/translator.rs` carries its reason and the upstream case it
maps to. Known upstream bugs stay visible there, not hidden: kiro
`max_tokens` ignored (hardcoded 32000) and remote `image_url` flattened to
text; Codex empty `tool_calls: []` and `input_image` `file_id` used as a
raw URL.
