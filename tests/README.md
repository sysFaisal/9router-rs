# Tests

Rust tests for this port. The supported entry point:

```bash
cargo test --test harness
```

`tests/harness.rs` is the single integration-test crate root. It declares its
submodules with `#[path]`:

- `tests/harness/registry.rs` — provider registry invariants (unique ids,
  unique aliases when present, non-empty static `models` for `llm` providers).
  Rewritten from upstream 9Router `tests/__baseline__/verify-providers.mjs` +
  `verify-alias.mjs`; data in `tests/harness/fixtures/registry.json`.
- `tests/harness/translator.rs` — request/response fixture contracts lifted from
  upstream `tests/translator/*.test.js`
  (`format-roundtrip`, `bugs-kiro`, `bugs-codexCli-responses`,
  `bugs-3905-deepseek-tool-type`, `golden-request`).
  Behavioural tests are `#[ignore]`d with reasons — see below.

Details, baselines, and the ignore list: `tests/harness/README.md`.

## Not wired yet (mirror stubs kept as-is)

Everything else under `tests/` is the 1:1 mirror of upstream `tests/`
(`unit/**` ~484 files, `translator/**`, `auth/**`, `__baseline__/*.rs`,
`vitest.config.rs`): `ponytail:` stubs holding a single `module_name()`.
They are not converted yet and are not test targets — files are converted
one by one into the harness; unconverted stubs stay put.

`autotests = false` in the root `Cargo.toml` keeps those mirror stubs
(including `vitest.config.rs`) from becoming test targets; a bare
`cargo test` runs the binary's unit tests plus the `harness` target.

## Upstream baseline

The upstream 9Router suite: ~938 pass / ~64 fail across 520 `*.test.js` files
(26 catalogued in `tests/__baseline__/known-fails.txt`, plus the cloud-worker
test importing a missing `cloud/` dir, the timing-out xai oauth test, and live
provider calls in `*.real.test.js`). The Rust harness covers the stable
registry + translator subset only — a fully green port is not the target.

## Behavioural translator tests

The 8 translator behavioural cases listed in `tests/harness/translator.rs`
now run directly against the real Rust translator engine in
`open-sse/translator/behavioural_tests.rs` (via `cargo test --bin 9router-rs behavioural_tests`).
They remain `#[ignore]`d inside the standalone `harness` integration-test
crate only because `router9-rs` is a binary crate with no `[lib]` target.
Known upstream quirks stay documented: Kiro `max_tokens` hardcoded to 32000
and remote `image_url` flattened to text; Codex empty `tool_calls: []` and
`input_image` `file_id` used as a raw URL.
