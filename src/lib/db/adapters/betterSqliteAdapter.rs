//! ponytail: port dari 9router `src/lib/db/adapters/betterSqliteAdapter.js` —
//! TIDAK di-port. Rantai adapter digantikan satu pool SQLx di driver.rs.
//! File tetap ada agar mirror struktur 1:1 utuh.

pub fn module_name() -> &'static str {
    "src/lib/db/adapters/betterSqliteAdapter.js"
}
