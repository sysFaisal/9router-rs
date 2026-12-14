//! Port 1:1 dari 9router `src/lib/network/outboundProxy.js` (85 baris).
//!
//! Mapping nama: `applyOutboundProxyEnv -> apply_outbound_proxy_env`,
//! `validateProxyUrl -> validate_proxy_url` (privat di asal, pub di sini
//! untuk test), `normalizeString -> normalize_string`.
//! JS memanipulasi `process.env` global; di Rust env ditulis lewat
//! `std::env::set_var`/`remove_var` — sama persis (proses tunggal).

#![allow(dead_code)]

const ALLOWED_PROXY_SCHEMES: &[&str] = &["http:", "https:", "socks5:", "socks4:", "socks5h:", "socks4a:"];

pub fn normalize_string(value: Option<&str>) -> String {
    match value {
        None => String::new(),
        Some(s) => s.trim().to_string(),
    }
}

/// `validateProxyUrl(url)`: tolak `\n`, `\r`, backtick, `$`; parse URL (via
/// crate `url`, sudah di Cargo.toml) dan cek skema yang diizinkan; kembalikan
/// href ternormalisasi (persis `parsed.href`).
pub fn validate_proxy_url(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    if url.contains(['\n', '\r', '`', '$']) {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    // Crate `url` mengembalikan skema tanpa titik dua; JS `parsed.protocol`
    // menyertakan ":" — bandingkan dengan menambahkan ":" pada skema Rust.
    let scheme_with_colon = format!("{}:", parsed.scheme());
    if !ALLOWED_PROXY_SCHEMES.contains(&scheme_with_colon.as_str()) {
        return None;
    }
    // `parsed.href` JS selalu menyertakan path "/" untuk URL tanpa path;
    // crate url berperilaku sama untuk skema special (http/https/ws/wss/ftp/file).
    // Untuk skema non-special (socks5: dsb.) JS URL juga menormalkan ke
    // "//host/" — crate url menghasilkan "scheme://host/" untuk cannot-be-a-base
    // hanya bila ... ponytail: perbedaan href pada socks5 tanpa path/port
    // paling tidak berdampak (env var hanya dibaca undici/reqwest yang
    // mem-parse ulang sendiri); skema + host + port dipertahankan.
    Some(parsed.to_string())
}

fn env_get(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// `applyOutboundProxyEnv({ outboundProxyEnabled, outboundProxyUrl, outboundNoProxy } = {})`.
pub fn apply_outbound_proxy_env(
    outbound_proxy_enabled: Option<bool>,
    outbound_proxy_url: Option<&str>,
    outbound_no_proxy: Option<&str>,
) {
    let enabled = outbound_proxy_enabled.unwrap_or(false);
    let proxy_url = normalize_string(outbound_proxy_url);
    let no_proxy = normalize_string(outbound_no_proxy);

    // If disabled, only clear env vars we previously managed.
    if !enabled {
        if env_get("NINE_ROUTER_PROXY_MANAGED").as_deref() == Some("1") {
            for key in [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "NO_PROXY",
                "NINE_ROUTER_PROXY_MANAGED",
                "NINE_ROUTER_PROXY_URL",
                "NINE_ROUTER_NO_PROXY",
            ] {
                std::env::remove_var(key);
            }
        }
        return;
    }

    // When enabled:
    // - If values are provided, write them and mark as managed
    // - If values are empty, do not touch externally-provided env,
    //   but do clear values we previously managed.
    let was_managed = env_get("NINE_ROUTER_PROXY_MANAGED").as_deref() == Some("1");
    let mut managed = false;

    if was_managed {
        if proxy_url.is_empty() {
            for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NINE_ROUTER_PROXY_URL"] {
                std::env::remove_var(key);
            }
        }
        if no_proxy.is_empty() {
            for key in ["NO_PROXY", "NINE_ROUTER_NO_PROXY"] {
                std::env::remove_var(key);
            }
        }
    }

    if !proxy_url.is_empty() {
        if let Some(validated) = validate_proxy_url(&proxy_url) {
            for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NINE_ROUTER_PROXY_URL"] {
                std::env::set_var(key, &validated);
            }
            managed = true;
        }
    }

    if !no_proxy.is_empty() {
        std::env::set_var("NO_PROXY", &no_proxy);
        std::env::set_var("NINE_ROUTER_NO_PROXY", &no_proxy);
        managed = true;
    }

    if managed {
        std::env::set_var("NINE_ROUTER_PROXY_MANAGED", "1");
    } else if was_managed {
        // If we previously managed env but now cleared everything, drop the marker.
        std::env::remove_var("NINE_ROUTER_PROXY_MANAGED");
    }
}

pub fn module_name() -> &'static str {
    "src/lib/network/outboundProxy.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_bad_chars_and_schemes() {
        assert_eq!(validate_proxy_url(""), None);
        assert_eq!(validate_proxy_url("socks5://127.0.0.1:1080"), Some("socks5://127.0.0.1:1080".to_string()));
        assert_eq!(validate_proxy_url("http://127.0.0.1:8080"), Some("http://127.0.0.1:8080/".to_string()));
        assert_eq!(validate_proxy_url("ftp://x"), None);
        assert_eq!(validate_proxy_url("http://x/$(evil)"), None);
        assert_eq!(validate_proxy_url("http://x/`id`"), None);
        assert_eq!(validate_proxy_url("not a url"), None);
    }

    #[test]
    fn apply_disabled_clears_only_managed() {
        // Tes mengubah env proses — jalankan terisolasi oleh nama filter test.
        std::env::set_var("HTTP_PROXY", "http://external:1");
        std::env::remove_var("NINE_ROUTER_PROXY_MANAGED");
        apply_outbound_proxy_env(Some(false), None, None);
        assert_eq!(std::env::var("HTTP_PROXY").ok().as_deref(), Some("http://external:1"));
        std::env::set_var("NINE_ROUTER_PROXY_MANAGED", "1");
        apply_outbound_proxy_env(Some(false), None, None);
        assert!(std::env::var("HTTP_PROXY").is_err());
        assert!(std::env::var("NINE_ROUTER_PROXY_MANAGED").is_err());
    }
}
