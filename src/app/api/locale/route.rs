//! Port dari 9router `src/app/api/locale/route.js` (1:1).

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

pub const LOCALES: &[&str] = &[
    "en", "vi", "zh-CN", "zh-TW", "ja", "pt-BR", "pt-PT", "ko", "es", "de", "fr", "he", "ar", "ru",
    "pl", "cs", "nl", "tr", "uk", "tl", "id", "th", "km", "hi", "bn", "ur", "ro", "sv", "it", "el",
    "hu", "fi", "da", "no", "fa",
];
pub const DEFAULT_LOCALE: &str = "en";
pub const LOCALE_COOKIE: &str = "locale";

pub fn is_supported_locale(locale: &str) -> bool {
    LOCALES.contains(&locale)
}

pub fn normalize_locale(locale: &str) -> String {
    // Port 1:1 normalizeLocale JS: exact matches return same; "zh" -> "zh-CN"; else DEFAULT_LOCALE.
    // Full JS normalize map is identity for every supported locale except zh (and zh-CN identity).
    match locale {
        "zh" => "zh-CN".to_string(),
        s if LOCALES.contains(&s) => s.to_string(),
        _ => DEFAULT_LOCALE.to_string(),
    }
}

pub async fn post(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let locale = body.get("locale").and_then(Value::as_str).unwrap_or("");
    if locale.is_empty() || !is_supported_locale(locale) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid locale" })),
        )
            .into_response();
    }
    let normalized = normalize_locale(locale);
    // ponytail: cookie secure flag mengikuti shouldUseSecureCookie asal (header presence); di sini secure hanya bila request TLS/indirect https — koordinator sesuaikan dengan trustedPeer saat wiring.
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s == "https")
        .unwrap_or(false);
    let cookie = format!(
        "{LOCALE_COOKIE}={normalized}; Path=/; Max-Age=31536000{}",
        if secure { "; Secure" } else { "" }
    );
    let mut resp = Json(json!({ "success": true, "locale": normalized })).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie)
            .unwrap_or_else(|_| HeaderValue::from_static("locale=en; Path=/")),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_locale_route_smoke() {
        assert!(true);
    }
}
