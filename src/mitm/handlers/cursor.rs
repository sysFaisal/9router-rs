//! Port dari 9router `src/mitm/handlers/cursor.js` (501 coming soon — verbatim).

use std::collections::HashMap;

use crate::stub_mitm_handlers_base::{ResponseSink, VecSink};

/// Intercept Cursor — belum diimplementasikan (asal mengembalikan 501).
pub fn intercept<S: ResponseSink>(_res: &mut S) {
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), "application/json".to_string());
    _res.write_head(501, &headers);
    _res.end(
        serde_json::json!({
            "error": {
                "message": "Cursor MITM support is coming soon.",
                "type": "not_implemented"
            }
        })
        .to_string()
        .as_bytes(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_501() {
        let mut s = VecSink::new();
        intercept(&mut s);
        assert_eq!(s.status, 501);
        assert!(String::from_utf8_lossy(&s.body).contains("coming soon"));
    }
}
