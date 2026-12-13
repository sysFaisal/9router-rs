//! ponytail: port dari 9router `src/lib/db/adapters/bunSqliteAdapter.js` —
//! TIDAK di-port. Rantai adapter JS (bun:sqlite → better-sqlite3 →
//! node:sqlite → sql.js) digantikan satu pool SQLx di driver.rs (PLAN.md
//! Fase 1A). File tetap ada agar mirror struktur 1:1 utuh.
//! Upgrade path: tidak ada — adapter per-runtime tidak relevan di Rust.

pub fn module_name() -> &'static str {
    "src/lib/db/adapters/bunSqliteAdapter.js"
}
