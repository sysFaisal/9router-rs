//! Port dari 9router `src/lib/db/helpers/nullBytes.js`: stripNullBytes.
//! SQLite binds TEXT sebagai C string NUL-terminated; string ber-NUL yang
//! terikat harus dibersihkan di boundary binding (driver.js asal:
//! withNullByteSafeParams) supaya write tidak abort / terpotong diam-diam.

/// `stripNullBytes(value)` untuk string; nilai lain diteruskan driver.
pub fn strip_null_bytes(value: &str) -> String {
    if !value.contains('\0') {
        value.to_string()
    } else {
        value.replace('\0', "")
    }
}

pub fn module_name() -> &'static str {
    "src/lib/db/helpers/nullBytes.js"
}
