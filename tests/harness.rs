//! 9router-rs test harness (Fase 7) — integration-test crate root.
//!
//! Single-root module tree per coordinator rule: the integration test crate
//! is this file; its submodules are declared here with `#[path]`. Cargo
//! discovers `tests/harness.rs` as the `harness` test target; files under
//! `tests/harness/` are only reachable through these declarations (they are
//! not separate targets).
//!
//! Coverage: registry invariants + translator fixture contracts. See
//! `tests/harness/README.md` for scope, baselines, and the ignore list.

#[path = "harness/registry.rs"]
pub mod registry;

#[path = "harness/translator.rs"]
pub mod translator;
