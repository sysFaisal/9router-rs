//! Port dari 9router `open-sse/executors/minimax-code.js` (83 baris).
//!
//! `MinimaxCodeExecutor extends DefaultExecutor` dengan provider dinamis
//! (`new MinimaxCodeExecutor("minimax-code")` / `("minimax-code-global")`):
//! constructor override `timeoutMs` (lihat [`MinimaxCodeExecutor::new`]),
//! `execute` mendelegasi ke super lalu `normalizeQuotaResponse`, dan
//! `refreshCredentials` lease/OAuth (ponytail di bawah).
//!
//! Lease mode di origin meminjam token dari broker desktop lokal
//! (`services/minimaxCodeLease.js`, socket unix/pipe + capability file) —
//! broker itu belum terport di slice ini, jadi koneksi lease tidak
//! pernah meminjam token: `execute` mengembalikan respons error 503 yang
//! jelas (pola `error_response` executor lain) dan `refresh_credentials`
//! lease mengembalikan `None`. Jalur OAuth mendelegasi ke
//! `refreshMiniMaxCodeToken` bila padanannya sudah ada di tree Rust —
//! saat slice ini ditulis `open-sse/services/tokenRefresh.rs` dan
//! `services/tokenRefresh/providers.rs` masih stub, jadi selalu `None`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::ExecuteArgs;
use super::chatgpt::error_response;
use super::default_executor::DefaultExecutor;

/// `QUOTA_RE` (minimax-code.js) persis asal, termasuk kata Mandarin:
/// `/insufficient|balance|credit|quota|exhaust|limit|余额|积分|额度|不足|用完|上限/i`.
/// Tanpa crate `regex`, substring case-insensitive pada teks yang sudah
/// di-lowercase sudah setara untuk kata-kata literal ini (Unicode
/// lowercase berlaku untuk hanzi apa adanya).
const QUOTA_WORDS: &[&str] = &[
    "insufficient",
    "balance",
    "credit",
    "quota",
    "exhaust",
    "limit",
    "余额",
    "积分",
    "额度",
    "不足",
    "用完",
    "上限",
];

/// `MINIMAX_CODE_RESPONSE_HEADERS_TIMEOUT_MS` (config/runtimeConfig.js
/// asal): `envMs("MINIMAX_CODE_RESPONSE_HEADERS_TIMEOUT_MS",
/// FETCH_CONNECT_TIMEOUT_MS)` — env positif menang, selain itu durasi
/// timeout koneksi default. Konstanta itu belum ada di
/// `open-sse/config/runtimeConfig.rs` (masih stub) pada slice ini, jadi
/// definisi lokal mengikuti asal langsung.
pub fn minimax_code_response_headers_timeout_ms() -> u64 {
    std::env::var("MINIMAX_CODE_RESPONSE_HEADERS_TIMEOUT_MS")
        .ok()
        .and_then(|v| {
            let t = v.trim();
            if t.is_empty() {
                None
            } else {
                t.parse::<u64>().ok()
            }
        })
        .filter(|n| *n > 0)
        .unwrap_or_else(super::base::fetch_connect_timeout_ms)
}

/// ponytail: padanan lokal `isLeaseConnection(credentials)` dari
/// `services/minimaxCodeLease.js` (`credentials?.authType === "mcode-lease"`).
/// Service lease itu masih stub di tree Rust dan broker desktop tidak
/// terport pada slice ini, tetapi predikatnya murni lokal — cukup
/// dibaca langsung agar jalur lease bisa ditandai tanpa meminjam token.
/// Upgrade path: ganti dengan `minimax_code_lease::is_lease_connection`
/// saat service lease terport.
fn is_lease_connection(credentials: &JsonValue) -> bool {
    credentials.get("authType").and_then(JsonValue::as_str) == Some("mcode-lease")
}

/// `QUOTA_RE.test(text)` — lihat doc [`QUOTA_WORDS`].
fn quota_re_test(text: &str) -> bool {
    let lower = text.to_lowercase();
    QUOTA_WORDS.iter().any(|w| lower.contains(w))
}

/// Header respons tanpa `content-length`/`content-encoding` (asal:
/// `headers.delete(...)` pada `new Headers(response.headers)`).
fn headers_without_encoding(
    source: &reqwest::header::HeaderMap,
) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in source.iter() {
        if name.as_str().eq_ignore_ascii_case("content-length")
            || name.as_str().eq_ignore_ascii_case("content-encoding")
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    headers
}

/// Bangun ulang `reqwest::Response` dari status/header/teks (pola
/// `rebuild_response` di claude.rs; tanpa crate baru).
fn rebuild_response(
    status: reqwest::StatusCode,
    headers: reqwest::header::HeaderMap,
    text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in headers.iter() {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    let http_response = builder.body(text).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `msg` pada cabang balance: `text.trim()`, lalu bila JSON parse sukses
/// `error.message ?? message ?? msg ?? base_resp.status_msg ?? <trim>`
/// (null/undefined JS dilewati; nilai non-string tetap dirangkai seperti
/// template literal JS).
fn quota_message(text: &str) -> String {
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<JsonValue>(text) {
        for candidate in [
            v.get("error").and_then(|e| e.get("message")),
            v.get("message"),
            v.get("msg"),
            v.get("base_resp").and_then(|b| b.get("status_msg")),
        ] {
            if let Some(c) = candidate {
                if !c.is_null() {
                    // JS template literal: string verbatim, other JSON
                    // values stringified (objects -> "[object Object]",
                    // numbers/bools plain).
                    return match c {
                        JsonValue::String(s) => s.clone(),
                        JsonValue::Number(n) => n.to_string(),
                        JsonValue::Bool(b) => b.to_string(),
                        _ => "[object Object]".to_string(),
                    };
                }
            }
        }
    }
    trimmed.to_string()
}

/// `normalizeQuotaResponse(response)` — port 1:1 (diekspor untuk test di
/// asal):
/// - status di luar 402/403/429: respons apa adanya;
/// - 429, atau 402/403 yang tidak menyebut balance: passthrough teks yang
///   sama dengan status/statusText asal, header tanpa
///   content-length/content-encoding;
/// - 402/403 yang menyebut balance: 429 JSON `rate_limit_error` dengan
///   pesan `usage limit reached: <msg>`, header asal (tanpa encoding)
///   + `content-type: application/json`.
pub async fn normalize_quota_response(response: reqwest::Response) -> reqwest::Response {
    let status = response.status();
    let status_code = status.as_u16();
    if status_code != 402 && status_code != 403 && status_code != 429 {
        return response;
    }

    let headers = response.headers().clone();
    let text = response.text().await.unwrap_or_default();

    if status_code == 429 || !quota_re_test(&text) {
        return rebuild_response(
            status,
            headers_without_encoding(&headers),
            text,
        );
    }

    let msg = quota_message(&text);
    let mut out_headers = headers_without_encoding(&headers);
    out_headers.insert(
        reqwest::header::CONTENT_TYPE,
        reqwest::header::HeaderValue::from_static("application/json"),
    );
    let body = json!({
        "type": "error",
        "error": {
            "type": "rate_limit_error",
            "message": format!("usage limit reached: {msg}"),
        },
    });
    rebuild_response(
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        out_headers,
        body.to_string(),
    )
}

/// `MinimaxCodeExecutor` (minimax-code.js) — `DefaultExecutor(provider)`
/// dengan `timeoutMs` dari `MINIMAX_CODE_RESPONSE_HEADERS_TIMEOUT_MS`,
/// normalize quota sesudah dispatch, dan refresh lease/OAuth.
#[derive(Clone)]
pub struct MinimaxCodeExecutor {
    pub inner: DefaultExecutor,
}

impl MinimaxCodeExecutor {
    /// `constructor(provider)`: `super(provider)`, lalu
    /// `this.config = { ...this.config, timeoutMs:
    /// MINIMAX_CODE_RESPONSE_HEADERS_TIMEOUT_MS }`. Timeout per-executor
    /// didukung tree lewat `cfg("timeoutMs")` di `base::execute_with`
    /// (timeout header-respons), jadi nilai disisipkan ke config inner
    /// di sini — DefaultExecutor tidak diubah.
    pub fn new(provider: &str) -> Self {
        let mut inner = DefaultExecutor::new(provider);
        if let Some(obj) = inner.base.config.as_mut().and_then(JsonValue::as_object_mut) {
            obj.insert(
                "timeoutMs".to_string(),
                JsonValue::Number(minimax_code_response_headers_timeout_ms().into()),
            );
        }
        MinimaxCodeExecutor { inner }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `execute(args)` — port perilaku asal dengan ponytail lease:
    /// - lease connection: JANGAN pinjam token dari broker (belum
    ///   terport) — kembalikan error 503 yang jelas;
    /// - selain itu: delegasi DefaultExecutor(provider) lalu
    ///   `normalize_quota_response` pada hasilnya.
    async fn execute_with_normalize(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        if is_lease_connection(credentials) {
            // ponytail: lease broker desktop (services/minimaxCodeLease.js)
            // belum terport — jangan pinjam token, jangan dispatch
            // tanpa token. Upgrade path: port lease client +
            // getLeaseToken, lalu pinjam `accessToken` per request
            // seperti asal sebelum super.execute.
            return Ok(error_response(
                503,
                "MiniMax Code lease broker is not ported yet: desktop app lease connection cannot borrow a token in this build",
            ));
        }
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream
        // ke body object sebelum dispatch.
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.inner.clone();
        let result = me
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials,
                    provider_overrides: None,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(normalize_quota_response(result.response).await)
    }

    /// `refreshCredentials(credentials, log)` asal:
    /// - lease: invalidate + pinjam lease baru — ponytail: broker belum
    ///   terport, selalu `None`;
    /// - OAuth tanpa `refreshToken`: `None` (persis asal);
    /// - OAuth dengan `refreshToken`: panggil padanan
    ///   `refreshMiniMaxCodeToken` bila sudah ada di tree Rust — saat ini
    ///   belum ada (`tokenRefresh.rs` stub), jadi `None` + ponytail.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        if is_lease_connection(credentials) {
            // ponytail: invalidateLeaseToken + getLeaseToken butuh broker
            // desktop lokal yang belum terport.
            return None;
        }
        if credentials
            .get("refreshToken")
            .and_then(JsonValue::as_str)
            .map(|s| s.is_empty())
            .unwrap_or(true)
        {
            return None;
        }
        // ponytail: `refreshMiniMaxCodeToken(provider, refreshToken, log)`
        // dari services/tokenRefresh.js belum ada padanan Rust di tree
        // (tokenRefresh.rs/providers.rs masih stub). Upgrade path:
        // panggil fungsi itu di sini begitu tokenRefresh terport.
        None
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for MinimaxCodeExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_normalize(&req.model, &req.body, true, &req.credentials).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_normalize(&req.model, &req.body, false, &req.credentials).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/minimax-code.js"
}
