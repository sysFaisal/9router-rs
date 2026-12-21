//! Strip NUL bytes before binding text to SQLite (C strings truncate or abort on NUL).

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
