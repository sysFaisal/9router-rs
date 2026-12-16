//! Port dari 9router `open-sse/handlers/imageGenerationCore.js` — 1:1.
//! Core image generation handler — orchestrator only. Provider-specific
//! URL/headers/body/parse/normalize live in `./imageProviders/{id}.js`.
//!
//! Nama JS->Rust: `handleImageGenerationCore -> handle_image_generation_core`,
//! `serializeRequestBody -> serialize_request_body`.
//!
//! ponytail (log JS): pemanggil asal meneruskan `log` dengan
//! `debug/info/warn("IMAGE"|"TOKEN", msg)`; di port ini diteruskan ke
//! `tracing` dengan target yang sama persis (`"IMAGE"`/`"TOKEN"`).
//! ponytail (Response JS): hasil `{ success, response, status?, error? }`
//! asal menjadi struct [`ImageGenerationResult`] berisi status + header +
//! body bytes yang sama persis (pola `utils/error.rs` repo ini).
//! ponytail (FormData): `serializeRequestBody` mengembalikan FormData
//! mentah bila input FormData; di Rust bentuk itu adalah
//! [`RequestBody::Multipart`] (`reqwest::multipart::Form`) yang hanya
//! dimiliki cloudflareAi — cabang lain selalu JSON/string persis asal.
//! ponytail (callback): `onCredentialsRefreshed`/`onRequestSuccess`/
//! `onUsage` JS adalah fungsi opsional; di Rust `Option<&dyn Fn>` —
//! dipanggil pada titik yang sama persis (termasuk `await` JS yang menyala
//! sinkron di port ini karena tidak ada I/O di dalam callback asal pada
//! jalur image; pemanggil non-blocking tetap aman).
//! Executor `noAuth`/`refreshCredentials` (JS: `getExecutor(provider)`):
//! dispatch seragam `crate::open_sse_executors::Executor::{no_auth,
//! refresh_credentials}` — varian tanpa override mengembalikan `None`
//! (base JS), persis cabang `refresh failed` asal. Retry loop 3x
//! `refreshWithRetry` asal dipertahankan (jeda attempt*1000ms).

#![allow(dead_code)]

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers_index::{get_image_adapter, ImageAdapter};
use crate::open_sse_utils_error::{create_error_result, format_provider_error, parse_upstream_error, CreateErrorResult};

/// `HTTP_STATUS` asal (`config/runtimeConfig.js`).
mod http_status {
    pub const BAD_REQUEST: u16 = 400;
    pub const UNAUTHORIZED: u16 = 401;
    pub const FORBIDDEN: u16 = 403;
    pub const BAD_GATEWAY: u16 = 502;
    pub const CLIENT_CLOSED_REQUEST: u16 = 499;
}

/// Hasil `handleImageGenerationCore` asal: `{ success, response, status?,
/// error? }`.
#[derive(Debug, Clone)]
pub struct ImageGenerationResult {
    pub success: bool,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub error: Option<String>,
}

impl ImageGenerationResult {
    fn ok_json(status: u16, body_text: &str) -> Self {
        ImageGenerationResult {
            success: true,
            status,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
            ],
            body: body_text.as_bytes().to_vec(),
            error: None,
        }
    }

    fn from_error(err: &CreateErrorResult) -> Self {
        ImageGenerationResult {
            success: false,
            status: err.status,
            headers: err.response.headers.clone(),
            body: serde_json::to_vec(&err.response.body).unwrap_or_default(),
            error: Some(err.error.clone()),
        }
    }
}

/// Opsi pemanggil (`streamToClient`, `binaryOutput`, callback) asal.
#[derive(Default)]
pub struct ImageOptions<'a> {
    pub stream_to_client: bool,
    pub binary_output: bool,
    /// Token abort klien (`request.signal` asal), clone berbagi status;
    /// `None` = tanpa polling (pemanggil non-HTTP/test). SECURITY: token
    /// tidak pernah masuk pesan error/log.
    pub abort: Option<tokio_util::sync::CancellationToken>,
    pub on_credentials_refreshed: Option<&'a (dyn Fn(&JsonValue) + Send + Sync)>,
    pub on_request_success: Option<&'a (dyn Fn() + Send + Sync)>,
    pub on_usage: Option<&'a (dyn Fn(&JsonValue) + Send + Sync)>,
}

/// Badan request yang siap dikirim (`serializeRequestBody` asal).
///
/// ponytail (multipart tanpa feature reqwest): feature `multipart` reqwest
/// tidak aktif di Cargo.toml; body multipart dirender manual oleh
/// `cloudflareAi` (pola `shared/qoder/attachments.rs`) dan boundary-nya
/// dibawa di `Multipart` agar header Content-Type bisa dibentuk di sini.
pub enum RequestBody {
    Text(String),
    Multipart { boundary: String, body: Vec<u8> },
}

impl RequestBody {
    fn is_multipart(&self) -> bool {
        matches!(self, RequestBody::Multipart { .. })
    }
}

/// `serializeRequestBody(requestBody)` asal.
fn serialize_request_body(body: &RequestBody) -> RequestBody {
    match body {
        // FormData diteruskan mentah oleh JS bila instance FormData.
        RequestBody::Multipart { boundary, body } => RequestBody::Multipart {
            boundary: boundary.clone(),
            body: body.clone(),
        },
        RequestBody::Text(s) => RequestBody::Text(s.clone()),
    }
}

/// Error executor asal dengan `.status`/`.resetsAtMs` (`Object.assign`).
#[derive(Debug, Clone)]
pub struct ExecutorDelegationError {
    pub message: String,
    pub status: Option<u16>,
    pub resets_at_ms: Option<i64>,
}

/// Abort klien: pesan konstan persis `"Request aborted"` (values-free,
/// tanpa URL/token/cookie) dipetakan ke 499 sebelum fallback 502;
/// status eksplisit lain dipertahankan apa adanya.
fn abort_status(message: &str, status: Option<u16>) -> Option<u16> {
    if message == "Request aborted" {
        Some(http_status::CLIENT_CLOSED_REQUEST)
    } else {
        status
    }
}

/// `body.output_format || "png"` -> (fmt, mime, ext) — cabang binaryOutput asal.
fn binary_format(body: &JsonValue) -> (String, &'static str) {
    let fmt = body
        .get("output_format")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("png")
        .to_lowercase();
    let mime = match fmt.as_str() {
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    };
    (fmt, mime)
}

/// Cabang binaryOutput asal (dua titik identik di JS: jalur executor dan
/// jalur fetch) — decode b64_json pertama (atau fetch url) ke bytes mentah.
async fn binary_output_result(
    final_body: &JsonValue,
    body: &JsonValue,
    adapter: &ImageAdapter,
) -> Option<ImageGenerationResult> {
    let first = final_body.get("data").and_then(JsonValue::as_array).and_then(|a| a.first());
    let mut b64 = first
        .and_then(|f| f.get("b64_json"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if b64.is_none() {
        if let Some(url) = first.and_then(|f| f.get("url")).and_then(JsonValue::as_str) {
            if let Ok(fetched) = crate::open_sse_handlers_image_providers__base::url_to_base64(url).await {
                b64 = Some(fetched);
            }
        }
    }
    let b64 = b64?;
    let buf = BASE64_STANDARD.decode(&b64).unwrap_or_default();
    let (fmt, mime) = binary_format(body);
    let ext = if fmt == "jpeg" { "jpg" } else { fmt.as_str() };
    let mut headers = vec![
        ("Content-Type".to_string(), mime.to_string()),
        (
            "Content-Disposition".to_string(),
            format!("inline; filename=\"image.{ext}\""),
        ),
        ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
    ];
    headers.extend(adapter.binary_response_headers(final_body));
    Some(ImageGenerationResult {
        success: true,
        status: 200,
        headers,
        body: buf,
        error: None,
    })
}

/// `formatProviderError(error, provider, model, status)` asal untuk cabang
/// executor/fetch (JS meneruskan object Error; port error.rs menerima
/// tuple pesan — lihat header modul utils/error di repo ini).
fn format_error(message: &str, provider: &str, model: &str, status: u16) -> String {
    format_provider_error(
        Some(message),
        None,
        None,
        None,
        Some(provider),
        Some(model),
        Some(&status.to_string()),
    )
}

/// `getExecutor(provider).noAuth` asal via dispatch Executor seragam.
fn executor_no_auth(provider: &str) -> bool {
    crate::open_sse_executors::get_executor(provider).no_auth()
}

/// `refreshWithRetry(() => executor.refreshCredentials(credentials, log), 3, log)`
/// asal: 3 attempt, jeda `attempt*1000` ms sebelum attempt > 0, semua
/// gagal -> `None` (pemanggil mencatat `refresh failed` persis asal).
async fn refresh_credentials_with_retry(
    provider: &str,
    credentials: &JsonValue,
) -> Option<JsonValue> {
    let executor = crate::open_sse_executors::get_executor(provider);
    for attempt in 0..3u32 {
        if attempt > 0 {
            tracing::debug!(
                target: "TOKEN_REFRESH",
                "Retry {attempt}/3 after {}ms",
                attempt * 1000
            );
            tokio::time::sleep(std::time::Duration::from_millis(u64::from(attempt) * 1000)).await;
        }
        if let Some(result) = executor.refresh_credentials(credentials).await {
            return Some(result);
        }
        tracing::warn!(
            target: "TOKEN_REFRESH",
            "Attempt {}/3 failed",
            attempt + 1
        );
    }
    tracing::warn!(target: "TOKEN_REFRESH", "All 3 retry attempts failed");
    None
}

/// `handleImageGenerationCore({...})` asal — orchestrator persis JS.
pub async fn handle_image_generation_core(
    body: &JsonValue,
    provider: &str,
    model: &str,
    credentials: &mut JsonValue,
    options: &ImageOptions<'_>,
) -> ImageGenerationResult {
    // if (!body.prompt)
    let prompt = body.get("prompt").and_then(JsonValue::as_str).filter(|s| !s.is_empty());
    let Some(prompt) = prompt else {
        return ImageGenerationResult::from_error(&create_error_result(
            http_status::BAD_REQUEST,
            "Missing required field: prompt",
            None,
            None,
        ));
    };

    let Some(adapter) = get_image_adapter(provider) else {
        return ImageGenerationResult::from_error(&create_error_result(
            http_status::BAD_REQUEST,
            &format!("Provider '{provider}' does not support image generation"),
            None,
            None,
        ));
    };

    // Executor-delegating adapters: skip manual URL/headers/body.
    if adapter.use_executor() {
        match execute_via_executor_adapter(&adapter, model, body, credentials, options.abort.clone()).await {
            Ok(response_body) => {
                if let Some(cb) = options.on_request_success {
                    cb();
                }
                let normalized = adapter.normalize(response_body.clone(), prompt);
                let final_body =
                    if normalized.get("created").map(|v| !v.is_null()).unwrap_or(false)
                        && normalized.get("data").and_then(JsonValue::as_array).is_some()
                    {
                        normalized
                    } else {
                        response_body
                    };
                if options.binary_output {
                    if let Some(result) = binary_output_result(&final_body, body, &adapter).await {
                        return result;
                    }
                }
                return ImageGenerationResult::ok_json(
                    200,
                    &serde_json::to_string(&final_body).unwrap_or_default(),
                );
            }
            Err(error) => {
                let status = abort_status(&error.message, error.status).unwrap_or(http_status::BAD_GATEWAY);
                let err_msg = format_error(&error.message, provider, model, status);
                tracing::debug!(target: "IMAGE", "Executor error: {err_msg}");
                return ImageGenerationResult::from_error(&create_error_result(
                    status,
                    &err_msg,
                    error.resets_at_ms,
                    None,
                ));
            }
        }
    }

    // buildUrl/buildBody/buildHeaders dengan try/catch BAD_REQUEST asal.
    let built = match build_adapter_request(&adapter, model, body, credentials).await {
        Ok(b) => b,
        Err(msg) => {
            let message = if msg.is_empty() {
                format!("Invalid {provider} image request")
            } else {
                msg
            };
            return ImageGenerationResult::from_error(&create_error_result(
                http_status::BAD_REQUEST,
                &message,
                None,
                None,
            ));
        }
    };
    let (url, headers, request_body) = built;

    let prompt_preview: String = prompt.chars().take(50).collect();
    tracing::debug!(
        target: "IMAGE",
        "{} | {} | prompt=\"{prompt_preview}...\"",
        provider.to_uppercase(),
        model
    );

    // fetch POST pertama.
    let mut provider_response = match send_request(&url, &headers, &request_body).await {
        Ok(r) => r,
        Err(error_msg) => {
            let err_msg = format_error(&error_msg, provider, model, http_status::BAD_GATEWAY);
            tracing::debug!(target: "IMAGE", "Fetch error: {err_msg}");
            return ImageGenerationResult::from_error(&create_error_result(
                http_status::BAD_GATEWAY,
                &err_msg,
                None,
                None,
            ));
        }
    };

    // 401/403 — token refresh (skipped for noAuth providers): executor
    // dispatch seragam (JS `executor = getExecutor(provider)` tepat di sini).
    let status_now = provider_response.status().as_u16();
    let may_refresh = !adapter.no_auth() && !executor_no_auth(provider);
    if may_refresh
        && (status_now == http_status::UNAUTHORIZED || status_now == http_status::FORBIDDEN)
    {
        let new_credentials = refresh_credentials_with_retry(provider, credentials).await;
        if let Some(new_creds) = &new_credentials {
            let has_token = new_creds.get("accessToken").map(|v| !v.is_null()).unwrap_or(false)
                || new_creds.get("apiKey").map(|v| !v.is_null()).unwrap_or(false);
            if has_token {
                tracing::info!(target: "TOKEN", "{} | refreshed for image generation", provider.to_uppercase());
                merge_credentials(credentials, new_creds);
                if let Some(cb) = options.on_credentials_refreshed {
                    cb(new_creds);
                }
                match rebuild_and_resend(&adapter, model, body, credentials, &url).await {
                    Ok(resp) => provider_response = resp,
                    Err(_) => {
                        tracing::warn!(target: "TOKEN", "{} | retry after refresh failed", provider.to_uppercase());
                    }
                }
            } else {
                tracing::warn!(target: "TOKEN", "{} | refresh failed", provider.to_uppercase());
            }
        } else {
            tracing::warn!(target: "TOKEN", "{} | refresh failed", provider.to_uppercase());
        }
    }

    // Adapter may rewrite a rejected request once (buildFallbackBody — codex).
    // ponytail: JS membaca `providerResponse.text()` lalu mengganti respons
    // bila fallback berhasil; reqwest response tidak bisa dibaca dua kali,
    // jadi status+teks error dibaca sekali ke buffer dan dipakai ulang oleh
    // cabang error di bawah (teks wire sama).
    let mut current_request_body = request_body;
    let mut pending_error: Option<(u16, String)> = None;
    let mut provider_response: Option<reqwest::Response> = Some(provider_response);
    if !provider_response.as_ref().unwrap().status().is_success() {
        let status = provider_response.as_ref().unwrap().status().as_u16();
        let response = provider_response.take().unwrap();
        let error_text = response.text().await.unwrap_or_default();
        let mut consumed = false;
        if let ImageAdapter::Codex = adapter {
            if let Some(fallback) =
                crate::open_sse_handlers_image_providers_codex::build_fallback_body(
                    &json!(current_fallback_source(&current_request_body)),
                    status,
                    &error_text,
                )
            {
                tracing::warn!(
                    target: "IMAGE",
                    "{} | {} | retrying with fallback request",
                    provider.to_uppercase(),
                    model
                );
                let fb_body = RequestBody::Text(serde_json::to_string(&fallback).unwrap_or_default());
                match send_request(&url, &adapter.build_headers(credentials, false, model, body), &fb_body).await {
                    Ok(resp) => {
                        provider_response = Some(resp);
                        current_request_body = fb_body;
                        consumed = true;
                    }
                    Err(_) => {
                        tracing::warn!(target: "IMAGE", "{} | {} | fallback request failed", provider.to_uppercase(), model);
                    }
                }
            }
        }
        if !consumed {
            pending_error = Some((status, error_text));
        }
    }

    if let Some((status, text)) = pending_error {
        let parsed = parse_upstream_error(status, &text, None::<fn(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>>);
        let err_msg = format_error(&parsed.message, provider, model, parsed.status_code);
        tracing::debug!(target: "IMAGE", "Provider error: {err_msg}");
        return ImageGenerationResult::from_error(&create_error_result(parsed.status_code, &err_msg, None, None));
    }
    // ponytail: setelah pending_error terpakai di atas, `provider_response`
    // selalu Some (kasus sukses awal atau fallback berhasil) — unwrap aman
    // karena cabang tanpa cadangan sudah return.
    let provider_response = provider_response.unwrap();
    if !provider_response.status().is_success() {
        // Fallback request also failed — error body is the NEW response's.
        let status = provider_response.status().as_u16();
        let text = provider_response.text().await.unwrap_or_default();
        let parsed = parse_upstream_error(status, &text, None::<fn(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>>);
        let err_msg = format_error(&parsed.message, provider, model, parsed.status_code);
        tracing::debug!(target: "IMAGE", "Provider error: {err_msg}");
        return ImageGenerationResult::from_error(&create_error_result(parsed.status_code, &err_msg, None, None));
    }

    // Parse provider response — adapter may override.
    let outcome = parse_adapter_response(
        &adapter,
        provider_response,
        &headers,
        &current_request_body,
        model,
        body,
        options,
    )
    .await;
    let parsed = match outcome {
        Ok(p) => p,
        Err(msg) => {
            return ImageGenerationResult::from_error(&create_error_result(
                http_status::BAD_GATEWAY,
                &msg,
                None,
                None,
            ));
        }
    };
    let parsed_json = match parsed {
        ParsedOutcome::Sse { content_type, headers: h, body: b } => {
            return ImageGenerationResult {
                success: true,
                status: 200,
                headers: {
                    let mut v = vec![("Content-Type".to_string(), content_type)];
                    v.extend(h);
                    v
                },
                body: b,
                error: None,
            }
        }
        ParsedOutcome::Json(v) => v,
    };

    if let Some(cb) = options.on_request_success {
        cb();
    }

    let normalized = adapter.normalize(parsed_json.clone(), prompt);
    let final_body = if normalized.get("created").map(|v| !v.is_null()).unwrap_or(false)
        && normalized.get("data").and_then(JsonValue::as_array).is_some()
    {
        normalized
    } else {
        parsed_json
    };

    if options.binary_output {
        if let Some(result) = binary_output_result(&final_body, body, &adapter).await {
            return result;
        }
    }

    ImageGenerationResult::ok_json(200, &serde_json::to_string(&final_body).unwrap_or_default())
}

/// Sumber fallback dari body saat ini sebagai JSON (untuk codex
/// `buildFallbackBody(requestBody, ...)` asal).
fn current_fallback_source(body: &RequestBody) -> JsonValue {
    match body {
        RequestBody::Text(s) => serde_json::from_str(s).unwrap_or(JsonValue::Null),
        RequestBody::Multipart { .. } => JsonValue::Null,
    }
}

fn merge_credentials(target: &mut JsonValue, new: &JsonValue) {
    if let (Some(t), Some(n)) = (target.as_object_mut(), new.as_object()) {
        for (k, v) in n {
            t.insert(k.clone(), v.clone());
        }
    }
}

/// Hasil parse adapter.
enum ParsedOutcome {
    Json(JsonValue),
    Sse { content_type: String, headers: Vec<(String, String)>, body: Vec<u8> },
}

/// `adapter.buildUrl/buildBody/buildHeaders` asal sebagai satu langkah.
async fn build_adapter_request(
    adapter: &ImageAdapter,
    model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
) -> Result<(String, Vec<(String, String)>, RequestBody), String> {
    let url = adapter.build_url(model, credentials, body)?;
    let (headers, request_body) = build_adapter_body_and_headers(adapter, model, body, credentials).await?;
    Ok((url, headers, request_body))
}

async fn build_adapter_body_and_headers(
    adapter: &ImageAdapter,
    model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
) -> Result<(Vec<(String, String)>, RequestBody), String> {
    match adapter {
        ImageAdapter::OpenAI(a) => {
            let rb = a.build_body(model, body);
            Ok((a.build_headers(credentials), RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default())))
        }
        ImageAdapter::Gemini => {
            let rb = crate::open_sse_handlers_image_providers_gemini::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_gemini::build_headers(),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::Codex => {
            let rb = crate::open_sse_handlers_image_providers_codex::build_body(model, body);
            Ok((
                crate::open_sse_handlers_image_providers_codex::build_headers(credentials, Some(&rb)),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::Sdwebui => {
            let rb = crate::open_sse_handlers_image_providers_sdwebui::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_sdwebui::build_headers(),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::Comfyui => {
            let rb = crate::open_sse_handlers_image_providers_comfyui::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_comfyui::build_headers(),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::Huggingface(a) => {
            let rb = a.build_body(model, body).await?;
            Ok((a.build_headers(credentials), RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default())))
        }
        ImageAdapter::Nanobanana => {
            let rb = crate::open_sse_handlers_image_providers_nanobanana::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_nanobanana::build_headers(credentials),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::FalAi => {
            let rb = crate::open_sse_handlers_image_providers_fal_ai::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_fal_ai::build_headers(credentials),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::StabilityAi => {
            let rb = crate::open_sse_handlers_image_providers_stability_ai::build_body(model, body);
            Ok((
                crate::open_sse_handlers_image_providers_stability_ai::build_headers(credentials),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::BlackForestLabs => {
            let rb = crate::open_sse_handlers_image_providers_black_forest_labs::build_body(body);
            Ok((
                crate::open_sse_handlers_image_providers_black_forest_labs::build_headers(credentials),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::Runwayml => {
            let rb = crate::open_sse_handlers_image_providers_runwayml::build_body(model, body);
            Ok((
                crate::open_sse_handlers_image_providers_runwayml::build_headers(credentials),
                RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
            ))
        }
        ImageAdapter::CloudflareAi => {
            match crate::open_sse_handlers_image_providers_cloudflare_ai::build_body(model, body).await {
                crate::open_sse_handlers_image_providers_cloudflare_ai::BuiltBody::Json(rb) => Ok((
                    crate::open_sse_handlers_image_providers_cloudflare_ai::build_headers(credentials, false),
                    RequestBody::Text(serde_json::to_string(&rb).unwrap_or_default()),
                )),
                crate::open_sse_handlers_image_providers_cloudflare_ai::BuiltBody::Multipart(m) => Ok((
                    crate::open_sse_handlers_image_providers_cloudflare_ai::build_headers(credentials, true),
                    RequestBody::Multipart { boundary: m.boundary, body: m.body },
                )),
            }
        }
        _ => Err("executor-driven adapter".to_string()),
    }
}

async fn rebuild_and_resend(
    adapter: &ImageAdapter,
    model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
    fallback_url: &str,
) -> Result<reqwest::Response, String> {
    // JS retry: buildBody/buildHeaders/buildUrl diulang dengan kredensial baru.
    let (mut url, headers, request_body) = build_adapter_request(adapter, model, body, credentials).await?;
    if url.is_empty() {
        url = fallback_url.to_string();
    }
    send_request(&url, &headers, &request_body).await
}

/// `fetch(url, { method: "POST", headers, body: serializeRequestBody })` asal.
async fn send_request(
    url: &str,
    headers: &[(String, String)],
    body: &RequestBody,
) -> Result<reqwest::Response, String> {
    let body = serialize_request_body(body);
    let client = reqwest::Client::new();
    let mut req = client.post(url);
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    match body {
        RequestBody::Text(s) => req = req.body(s),
        RequestBody::Multipart { boundary, body } => {
            req = req
                .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
                .body(body);
        }
    }
    req.send().await.map_err(|e| e.to_string())
}

/// `adapter.parseResponse(...)` asal / `providerResponse.json()` default.
async fn parse_adapter_response(
    adapter: &ImageAdapter,
    response: reqwest::Response,
    headers: &[(String, String)],
    request_body: &RequestBody,
    _model: &str,
    _body: &JsonValue,
    options: &ImageOptions<'_>,
) -> Result<ParsedOutcome, String> {
    match adapter {
        ImageAdapter::BlackForestLabs => {
            let parsed = crate::open_sse_handlers_image_providers_black_forest_labs::parse_response(response, headers).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::FalAi => {
            let parsed = crate::open_sse_handlers_image_providers_fal_ai::parse_response(response, headers).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::Nanobanana => {
            let parsed = crate::open_sse_handlers_image_providers_nanobanana::parse_response(response, headers).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::Runwayml => {
            let parsed = crate::open_sse_handlers_image_providers_runwayml::parse_response(response, headers).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::CloudflareAi => {
            let parsed = crate::open_sse_handlers_image_providers_cloudflare_ai::parse_response(response).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::Huggingface(a) => {
            let parsed = a.parse_response(response).await?;
            Ok(ParsedOutcome::Json(parsed))
        }
        ImageAdapter::Codex => {
            let rb = current_fallback_source(request_body);
            let on_usage = |v: JsonValue| {
                if let Some(cb) = options.on_usage {
                    cb(&v);
                }
            };
            let on_success = || {
                if let Some(cb) = options.on_request_success {
                    cb();
                }
            };
            let outcome = crate::open_sse_handlers_image_providers_codex::parse_response(
                response,
                Some(&rb),
                options.stream_to_client,
                Some(&on_usage),
                &on_success,
            )
            .await?;
            match outcome {
                crate::open_sse_handlers_image_providers_codex::ParseOutcome::Json(v) => Ok(ParsedOutcome::Json(v)),
                crate::open_sse_handlers_image_providers_codex::ParseOutcome::SseResponse { content_type, headers, body } => {
                    Ok(ParsedOutcome::Sse { content_type, headers, body })
                }
            }
        }
        _ => {
            let parsed: JsonValue = response.json().await.map_err(|e| e.to_string())?;
            Ok(ParsedOutcome::Json(parsed))
        }
    }
}

/// `adapter.executeViaExecutor(model, body, credentials, log)` asal —
/// dispatch per varian executor-driven.
async fn execute_via_executor_adapter(
    adapter: &ImageAdapter,
    model: &str,
    body: &JsonValue,
    credentials: &mut JsonValue,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<JsonValue, ExecutorDelegationError> {
    let map_err = |e: String| {
        let status = abort_status(&e, None);
        ExecutorDelegationError {
            message: e,
            status,
            resets_at_ms: None,
        }
    };
    match adapter {
        ImageAdapter::Antigravity => {
            crate::open_sse_handlers_image_providers_antigravity::execute_via_executor(model, body, credentials)
                .await
                .map_err(|e| ExecutorDelegationError {
                    message: e.message.clone(),
                    status: abort_status(&e.message, e.status),
                    resets_at_ms: e.resets_at_ms,
                })
        }
        ImageAdapter::MuseWeb => {
            crate::open_sse_handlers_image_providers_muse_web::execute_via_executor(body, credentials, abort)
                .await
                .map_err(map_err)
        }
        ImageAdapter::ChatgptWeb => {
            crate::open_sse_handlers_image_providers_chatgpt_web::execute_via_executor(model, body, credentials, abort)
                .await
                .map_err(map_err)
        }
        ImageAdapter::GeminiWeb => {
            crate::open_sse_handlers_image_providers_gemini_web::execute_via_executor(model, body, credentials, abort)
                .await
                .map_err(map_err)
        }
        ImageAdapter::GrokWeb => {
            crate::open_sse_handlers_image_providers_grok_web::execute_via_executor(body, credentials, abort)
                .await
                .map_err(map_err)
        }
        ImageAdapter::VeoAiFreeWeb => {
            crate::open_sse_handlers_image_providers_veoaifree_web::execute_via_executor(body, credentials)
                .await
                .map_err(map_err)
        }
        ImageAdapter::UcWeb => {
            crate::open_sse_handlers_image_providers_uc_web::execute_via_executor(model, body, credentials, abort)
                .await
                .map_err(map_err)
        }
        _ => Err(map_err("not an executor-driven adapter".to_string())),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageGenerationCore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_exact_match_maps_to_499() {
        assert_eq!(abort_status("Request aborted", None), Some(499));
        assert_eq!(abort_status("Request aborted", Some(502)), Some(499));
        assert_eq!(abort_status("upstream failed", Some(429)), Some(429));
        assert_eq!(abort_status("upstream failed", None), None);
        // Exact match saja: substring yang mengandung abort tidak dipetakan.
        assert_eq!(abort_status("failed: Request aborted", None), None);
    }

    #[tokio::test]
    async fn missing_prompt_is_bad_request() {
        let mut creds = json!({});
        let opts = ImageOptions::default();
        let out = handle_image_generation_core(&json!({}), "openai", "gpt-image-1", &mut creds, &opts).await;
        assert!(!out.success);
        assert_eq!(out.status, 400);
        let body: JsonValue = serde_json::from_slice(&out.body).unwrap();
        assert_eq!(body["error"]["message"], "Missing required field: prompt");
    }

    #[tokio::test]
    async fn unknown_provider_is_bad_request() {
        let mut creds = json!({});
        let opts = ImageOptions::default();
        let out = handle_image_generation_core(&json!({"prompt": "p"}), "tidak-ada", "m", &mut creds, &opts).await;
        assert!(!out.success);
        assert_eq!(out.status, 400);
        let body: JsonValue = serde_json::from_slice(&out.body).unwrap();
        assert!(body["error"]["message"].as_str().unwrap().contains("does not support image generation"));
    }

    #[tokio::test]
    async fn executor_refresh_without_token_stays_none() {
        // Dispatch nyata: base variants/claude tanpa jalur refresh -> None
        // (tanpa jaringan), persis cabang refresh-failed asal.
        assert!(refresh_credentials_with_retry("claude", &json!({ "accessToken": "a" })).await.is_none());
        assert!(executor_no_auth("opencode"));
        assert!(!executor_no_auth("claude"));
    }

    #[tokio::test]
    async fn chatgpt_web_seam_delegates_to_executor() {
        // Seam kini delegasi nyata ke ChatGptWebExecutor::generate_media;
        // credentials kosong gagal di executor (bukan pesan seam mati),
        // tanpa network call.
        let mut creds = json!({});
        let opts = ImageOptions::default();
        let out = handle_image_generation_core(&json!({"prompt": "p"}), "chatgpt-web", "gpt-image", &mut creds, &opts).await;
        assert!(!out.success);
        let body: JsonValue = serde_json::from_slice(&out.body).unwrap();
        let message = body["error"]["message"].as_str().unwrap();
        assert!(
            !message.contains("executor not found"),
            "seam must delegate to the real executor, got: {message}"
        );
    }
}
