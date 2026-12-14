//! Port dari 9router `open-sse/executors/veoaifree-web.js` (220 baris).
//!
//! `VeoAiFreeWebExecutor extends BaseExecutor("veoaifree-web", {id, baseUrl})`:
//! WordPress AJAX API di veoaifree.com tanpa auth — nonce dari homepage,
//! `postAjax` aksi `veo_video_generator`, video: submit
//! `full-video-generate` -> poll `final-video-results` (30 x 20 dtk) ->
//! download artifact mp4 (SSRF guard host, redirect <=3, cap 100MB stream,
//! retry status 202/404/409/425 sampai 12x), image: generator nano-banana.
//!
//! `execute` asal selalu membalas 400 media-provider (chat tidak didukung);
//! `generateMedia` adalah jalur kerja aslinya (dipanggil
//! handlers `videoCore`/`imageProviders/veoaifree-web`), diport sebagai
//! [`GenerateMediaArgs`]/[`MediaItem`] karena trait `ChatExecutor` chatCore
//! tidak punya slot generateMedia dan scope slice ini hanya file ini +
//! blok registrasinya di index.rs.
//!
//! SSRF helper `isPrivateAddress`/`assertPublicHost` lokal file ini persis
//! asal (`node:net isIP` -> parse `IpAddr`, `dns.promises.lookup` ->
//! `tokio::net::lookup_host`); sengaja TIDAK reuse `concerns/image.rs`
//! (kontraknya pin DNS untuk fetch gambar chat — di sini hanya validasi
//! host artifact sebelum download).
//!
//! `sessionFetch`: cookie jar lokal per request persis asal
//! (`getSetCookie` bila ada -> semua nilai `Set-Cookie`; fallback header
//! tunggal), timeout fetch 30 dtk + signal gabungan. Cookie tidak pernah
//! masuk log.
//!
//! ponytail: signal asal `AbortSignal` dipetakan ke
//! `Option<Arc<AtomicBool>>` (true = abort; tidak ada pola CancellationToken
//! di tree, pola sama dengan `concerns/image.rs` FetchImageOptions) dan log
//! `log?.info?.("VEOAI-FREE", msg)` dipetakan ke
//! `tracing::info!(target: "VEOAI-FREE", ...)` (pola executor lain).
//! Naikkan ke token bersama bersama bila tree menyediakannya.

#![allow(dead_code)]

use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Value as JsonValue};

use super::base::{BaseExecutor, Headers};

/// `BASE_URL` (veoaifree-web.js).
pub const BASE_URL: &str = "https://veoaifree.com";
/// `AJAX_URL` (veoaifree-web.js).
pub const AJAX_URL: &str = "https://veoaifree.com/wp-admin/admin-ajax.php";
/// `USER_AGENT` (veoaifree-web.js).
pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";
/// `POLL_INTERVAL_MS` (veoaifree-web.js).
pub const POLL_INTERVAL_MS: u64 = 20000;
/// `MAX_POLLS` (veoaifree-web.js) — asal: 10 minutes.
pub const MAX_POLLS: usize = 30;
/// `FETCH_TIMEOUT_MS` (veoaifree-web.js).
pub const FETCH_TIMEOUT_MS: u64 = 30000;
/// `ARTIFACT_MAX_BYTES` (veoaifree-web.js) — 100MB.
pub const ARTIFACT_MAX_BYTES: usize = 100 * 1024 * 1024;
/// `ARTIFACT_MAX_REDIRECTS` (veoaifree-web.js).
pub const ARTIFACT_MAX_REDIRECTS: usize = 3;
/// `ARTIFACT_READY_MAX_ATTEMPTS` (veoaifree-web.js).
pub const ARTIFACT_READY_MAX_ATTEMPTS: usize = 12;
/// `ARTIFACT_READY_RETRY_INTERVAL_MS` (veoaifree-web.js).
pub const ARTIFACT_READY_RETRY_INTERVAL_MS: u64 = 5000;
/// `RETRYABLE_ARTIFACT_STATUSES` (veoaifree-web.js).
pub const RETRYABLE_ARTIFACT_STATUSES: &[u16] = &[202, 404, 409, 425];

/// `isPrivateAddress(addr)` — port 1:1: strip `[]`, unmap `::ffff:`,
/// IPv4 0/10/127/>=224, 172.16-31, 192.168, 169.254; IPv6 `::1`, fc/fd,
/// fe80/fe9/fea/feb persis asal (JS `Number(...)` pada octet tak valid = NaN,
/// perbandingan NaN false — diwakili 0 di sini karena cabang false tetap
/// sama untuk octet pertama/kedua tak valid).
pub fn is_private_address(addr: &str) -> bool {
    let lower = addr.to_lowercase();
    let raw: &str = lower
        .trim_start_matches('[')
        .trim_end_matches(']');
    let mapped = raw.strip_prefix("::ffff:").unwrap_or(raw);
    if mapped.contains('.') {
        let mut octets = mapped.split('.').map(|part| part.parse::<i64>().unwrap_or(0));
        let o1 = octets.next().unwrap_or(0);
        let o2 = octets.next().unwrap_or(0);
        return o1 == 0
            || o1 == 10
            || o1 == 127
            || o1 >= 224
            || (o1 == 172 && o2 >= 16 && o2 <= 31)
            || (o1 == 192 && o2 == 168)
            || (o1 == 169 && o2 == 254);
    }
    // IPv6: loopback, unique-local fc00::/7, link-local fe80::/10.
    mapped == "::1"
        || mapped.starts_with("fc")
        || mapped.starts_with("fd")
        || mapped.starts_with("fe80")
        || mapped.starts_with("fe9")
        || mapped.starts_with("fea")
        || mapped.starts_with("feb")
}

/// `assertPublicHost(hostname)` — port 1:1: IP literal dicek langsung
/// (`isIP` -> `IpAddr::from_str`); selain itu DNS lookup `all:true`
/// (`tokio::net::lookup_host`); kosong -> "artifact host could not be
/// resolved", ada private -> "artifact host resolves to a blocked address",
/// literal private -> "artifact host is a blocked address" (verbatim).
pub async fn assert_public_host(hostname: &str) -> Result<(), String> {
    let bare = if hostname.starts_with('[') && hostname.ends_with(']') {
        &hostname[1..hostname.len() - 1]
    } else {
        hostname
    };
    if IpAddr::from_str(bare).is_ok() {
        if is_private_address(bare) {
            return Err("artifact host is a blocked address".to_string());
        }
        return Ok(());
    }
    let resolved: Vec<IpAddr> = match tokio::net::lookup_host((bare, 0)).await {
        Ok(addrs) => addrs.map(|sa: SocketAddr| sa.ip()).collect(),
        Err(_) => Vec::new(),
    };
    if resolved.is_empty() {
        return Err("artifact host could not be resolved".to_string());
    }
    for address in &resolved {
        if is_private_address(&address.to_string()) {
            return Err("artifact host resolves to a blocked address".to_string());
        }
    }
    Ok(())
}

/// `buildContext(signal)` asal — jar cookie lokal per request.
#[derive(Clone)]
pub struct SessionContext {
    pub cookie_header: String,
    pub signal: Option<Arc<AtomicBool>>,
}

pub fn build_context(signal: Option<Arc<AtomicBool>>) -> SessionContext {
    SessionContext {
        cookie_header: String::new(),
        signal,
    }
}

/// `mergeSetCookies(context, response)` — port 1:1: semua nilai
/// `Set-Cookie` bila tersedia (`getSetCookie()` memisah per header;
/// `HeaderMap::get_all` padanannya), fallback satu header tunggal;
/// pair `name=value` dari segmen sebelum `;` pertama (value kosong
/// diabaikan, persis asal `pair.slice(eq + 1)` truthy).
/// Cookie tidak pernah di-log.
pub fn merge_set_cookies(context: &mut SessionContext, headers: &reqwest::header::HeaderMap) {
    let set_cookies: Vec<String> = {
        let values: Vec<String> = headers
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_string))
            .collect();
        if !values.is_empty() {
            values
        } else {
            match headers.get(reqwest::header::SET_COOKIE).and_then(|v| v.to_str().ok()) {
                Some(v) if !v.is_empty() => vec![v.to_string()],
                _ => Vec::new(),
            }
        }
    };
    if set_cookies.is_empty() {
        return;
    }
    // Vec berurutan = Map JS (urutan sisip dipertahankan; set menimpa nilai).
    let mut jar: Vec<(String, String)> = Vec::new();
    let jar_set = |jar: &mut Vec<(String, String)>, name: String, value: String| {
        if let Some((_, v)) = jar.iter_mut().find(|(k, _)| *k == name) {
            *v = value;
        } else {
            jar.push((name, value));
        }
    };
    for part in context.cookie_header.split(';').filter(|p| !p.is_empty()) {
        let part = part.trim();
        if let Some(eq) = part.find('=') {
            if eq > 0 {
                jar_set(&mut jar, part[..eq].to_string(), part[eq + 1..].to_string());
            }
        }
    }
    for set_cookie in &set_cookies {
        let pair = set_cookie.split(';').next().unwrap_or("").trim();
        if let Some(eq) = pair.find('=') {
            if eq > 0 && !pair[eq + 1..].is_empty() {
                jar_set(&mut jar, pair[..eq].trim().to_string(), pair[eq + 1..].to_string());
            }
        }
    }
    context.cookie_header = jar
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
}

/// `sessionFetch(context, url, init)` asal: header User-Agent/Referer asal,
/// Cookie dari jar bila init tidak menyetelnya, timeout
/// [`FETCH_TIMEOUT_MS`] dengan pesan "veoaifree request timed out", signal
/// gabungan (context abort bila sudah ter-set di awal; race tengah-request
/// ditangani timeout + cek flag oleh pemanggil poll). Cookie dari upstream
/// tidak masuk log.
async fn session_fetch(
    context: &mut SessionContext,
    url: &str,
    method: &str,
    headers: &Headers,
    body: Option<String>,
    redirect_manual: bool,
) -> Result<reqwest::Response, String> {
    if context.signal.as_ref().is_some_and(|s| s.load(Ordering::Relaxed)) {
        return Err("aborted".to_string());
    }
    let mut req_headers = Headers::new();
    req_headers.set("User-Agent", USER_AGENT);
    req_headers.set("Referer", &format!("{BASE_URL}/"));
    req_headers.assign(headers);
    if !context.cookie_header.is_empty() && req_headers.get("Cookie").is_none() {
        req_headers.set("Cookie", &context.cookie_header);
    }
    let headers_map = req_headers.to_header_map()?;
    let mut builder = reqwest::Client::builder();
    if redirect_manual {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    let client = builder
        .build()
        .map_err(|e| format!("upstream request failed: {e}"))?;
    let mut request = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    }
    .headers(headers_map);
    if let Some(body) = body {
        request = request.body(body);
    }
    let send = tokio::time::timeout(Duration::from_millis(FETCH_TIMEOUT_MS), request.send());
    match send.await {
        Ok(Ok(response)) => {
            // Header disalin sebelum body dikonsumsi pemanggil (merge
            // asal membaca response.headers segera setelah fetch).
            let snapshot = response.headers().clone();
            merge_set_cookies(context, &snapshot);
            Ok(response)
        }
        Ok(Err(e)) => Err(format!("upstream request failed: {e}")),
        Err(_) => Err("veoaifree request timed out".to_string()),
    }
}

/// `fetchNonce(context)` asal: GET homepage, ekstrak `nonce":"<hex>"`.
async fn fetch_nonce(context: &mut SessionContext) -> Result<String, String> {
    let res = session_fetch(context, BASE_URL, "GET", &Headers::new(), None, false).await?;
    let html = res
        .text()
        .await
        .map_err(|e| format!("upstream request failed: {e}"))?;
    match extract_nonce(&html) {
        Some(nonce) => Ok(nonce),
        None => Err(
            "failed to extract CSRF nonce from veoaifree.com (site layout changed or rate limited)"
                .to_string(),
        ),
    }
}

/// Regex asal `/nonce":"([a-f0-9]+)"/` (ekstrak murni, bisa diuji offline).
pub fn extract_nonce(html: &str) -> Option<String> {
    let needle = "nonce\":\"";
    let start = html.find(needle)? + needle.len();
    let rest = &html[start..];
    let hex_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_hexdigit() && !(b'A'..=b'F').contains(b))
        .count();
    if hex_len == 0 {
        return None;
    }
    let candidate = &rest[..hex_len];
    if rest[hex_len..].starts_with('"') {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// `postAjax(context, nonce, params)` asal: POST `URLSearchParams`
/// `{action: "veo_video_generator", nonce, ...params}` ke `AJAX_URL`.
async fn post_ajax(
    context: &mut SessionContext,
    nonce: &str,
    params: &[(&str, &str)],
) -> Result<String, String> {
    let mut pairs: Vec<(String, String)> = vec![
        ("action".to_string(), "veo_video_generator".to_string()),
        ("nonce".to_string(), nonce.to_string()),
    ];
    for (k, v) in params {
        pairs.push((k.to_string(), v.to_string()));
    }
    let body = form_urlencode(&pairs);
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/x-www-form-urlencoded");
    headers.set("Origin", BASE_URL);
    let res = session_fetch(context, AJAX_URL, "POST", &headers, Some(body), false).await?;
    res.text()
        .await
        .map_err(|e| format!("upstream request failed: {e}"))
}

/// `URLSearchParams` JS (application/x-www-form-urlencoded): spasi -> `+`,
/// unreserved `A-Z a-z 0-9 - _ . *` dipertahankan (pola sama github.rs).
fn form_urlencode(params: &[(String, String)]) -> String {
    fn encode_component(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    out.push(b as char)
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }
    params
        .iter()
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `mapAspectRatio(size, prefix)` asal: 9:16/portrait -> `{prefix}_PORTRAIT`,
/// 1:1/square -> `{prefix}_SQUARE`, selainnya `{prefix}_LANDSCAPE`.
pub fn map_aspect_ratio(size: Option<&str>, prefix: &str) -> String {
    let value = size.unwrap_or("").to_lowercase();
    if value.contains("9:16") || value.contains("portrait") {
        format!("{prefix}_PORTRAIT")
    } else if value.contains("1:1") || value.contains("square") {
        format!("{prefix}_SQUARE")
    } else {
        format!("{prefix}_LANDSCAPE")
    }
}

/// Error download artifact dengan flag `retryable` (asal:
/// `Object.assign(new Error("artifact not available yet"), {retryable: true})`).
#[derive(Debug, Clone)]
pub struct ArtifactError {
    pub message: String,
    pub retryable: bool,
}

impl From<String> for ArtifactError {
    fn from(message: String) -> Self {
        ArtifactError {
            message,
            retryable: false,
        }
    }
}

/// `downloadArtifact(context, artifactUrl)` asal: hanya HTTPS,
/// `assertPublicHost` sebelum fetch, redirect manual <= 3 (lokasi relatif
/// digabung terhadap URL saat ini), status retryable -> error retryable,
/// content-type harus video/mp4 atau application/octet-stream, MP4 `ftyp`
/// di offset 4, cap [`ARTIFACT_MAX_BYTES`] saat stream-read.
async fn download_artifact(
    context: &mut SessionContext,
    artifact_url: &str,
) -> Result<Vec<u8>, ArtifactError> {
    let mut current_url = artifact_url.to_string();
    for _redirect in 0..=ARTIFACT_MAX_REDIRECTS {
        let url = reqwest::Url::parse(&current_url)
            .map_err(|e| format!("invalid artifact URL: {e}"))?;
        if url.scheme() != "https" {
            return Err("artifact URL must use HTTPS".to_string().into());
        }
        let host = url.host_str().unwrap_or("");
        assert_public_host(host)
            .await
            .map_err(ArtifactError::from)?;
        let response = session_fetch(
            context,
            url.as_str(),
            "GET",
            &Headers::new(),
            None,
            true,
        )
        .await
        .map_err(ArtifactError::from)?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
                .ok_or_else(|| ArtifactError::from("artifact redirect is missing a destination".to_string()))?;
            current_url = url
                .join(&location)
                .map_err(|e| format!("invalid artifact redirect: {e}"))?
                .to_string();
            continue;
        }
        if RETRYABLE_ARTIFACT_STATUSES.contains(&status) {
            return Err(ArtifactError {
                message: "artifact not available yet".to_string(),
                retryable: true,
            });
        }
        if !response.status().is_success() {
            return Err(format!("artifact download failed (HTTP {status})").into());
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if content_type != "video/mp4" && content_type != "application/octet-stream" {
            return Err(format!("artifact returned unsupported content type ({content_type})").into());
        }
        let mut response = response;
        let mut buffer: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| format!("upstream request failed: {e}"))? {
            if buffer.len() + chunk.len() > ARTIFACT_MAX_BYTES {
                return Err("artifact exceeds 100MB limit".to_string().into());
            }
            buffer.extend_from_slice(&chunk);
        }
        if buffer.len() < 12 || &buffer[4..8] != b"ftyp" {
            return Err("artifact is not a valid MP4 file".to_string().into());
        }
        return Ok(buffer);
    }
    Err("artifact exceeded the redirect limit".to_string().into())
}

/// `downloadArtifactWithRetry(context, artifactUrl)` asal: retry hanya
/// error retryable, jeda [`ARTIFACT_READY_RETRY_INTERVAL_MS`], sampai
/// [`ARTIFACT_READY_MAX_ATTEMPTS`] kali.
async fn download_artifact_with_retry(
    context: &mut SessionContext,
    artifact_url: &str,
) -> Result<Vec<u8>, ArtifactError> {
    let mut last_error: Option<ArtifactError> = None;
    for _attempt in 0..ARTIFACT_READY_MAX_ATTEMPTS {
        match download_artifact(context, artifact_url).await {
            Ok(buffer) => return Ok(buffer),
            Err(error) => {
                if !error.retryable {
                    return Err(error);
                }
                last_error = Some(error);
                tokio::time::sleep(Duration::from_millis(
                    ARTIFACT_READY_RETRY_INTERVAL_MS,
                ))
                .await;
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        ArtifactError::from("artifact did not become available in time".to_string())
    }))
}

/// Satu item hasil `generateMedia` asal: `{url}` | `{b64, mime}`.
#[derive(Debug, Clone)]
pub struct MediaItem {
    pub url: Option<String>,
    pub b64: Option<String>,
    pub mime: Option<String>,
}

impl MediaItem {
    pub fn new_url(url: String) -> Self {
        MediaItem {
            url: Some(url),
            b64: None,
            mime: None,
        }
    }
    pub fn new_b64(b64: String, mime: &str) -> Self {
        MediaItem {
            url: None,
            b64: Some(b64),
            mime: Some(mime.to_string()),
        }
    }
}

/// Argumen `generateMedia({prompt, kind, size, credentials, signal, log})`
/// asal. `credentials` tidak dipakai asal (tanpa auth) dan diterima apa
/// adanya; `log` asal dipetakan ke tracing (lihat header modul).
pub struct GenerateMediaArgs<'a> {
    pub prompt: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub size: Option<&'a str>,
    pub credentials: &'a JsonValue,
}

/// `VeoAiFreeWebExecutor` (veoaifree-web.js).
#[derive(Clone)]
pub struct VeoAiFreeWebExecutor {
    pub base: BaseExecutor,
}

impl VeoAiFreeWebExecutor {
    /// `constructor()`: `super("veoaifree-web", {id: "veoaifree-web", baseUrl: BASE_URL})`.
    pub fn new() -> Self {
        VeoAiFreeWebExecutor {
            base: BaseExecutor::new(
                "veoaifree-web",
                Some(json!({ "id": "veoaifree-web", "baseUrl": BASE_URL })),
            ),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `execute()` asal: selalu 400 media-provider. Dibangun lewat
    /// `axum::http::Response` + `reqwest::Response::from` (pola sama
    /// dengan `rebuild_response` claude.rs).
    pub fn execute(&self) -> Result<reqwest::Response, String> {
        let body = serde_json::to_string(&json!({
            "error": {
                "message": "veoaifree-web is a media provider — use /v1/images/generations or /v1/videos/generations",
                "type": "invalid_request",
            }
        }))
        .map_err(|e| format!("serialize request body: {e}"))?;
        let builder = axum::http::Response::builder()
            .status(400)
            .header("Content-Type", "application/json");
        let http_response = builder
            .body(body)
            .map_err(|e| format!("invalid response builder: {e}"))?;
        Ok(reqwest::Response::from(http_response))
    }

    /// `generateMedia({prompt, kind = "video", size, credentials, signal, log})`
    /// asal 1:1. `signal` flag abort opsional (lihat header modul).
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs<'_>,
        signal: Option<Arc<AtomicBool>>,
    ) -> Result<Vec<MediaItem>, String> {
        let kind = args.kind.unwrap_or("video");
        if kind != "video" && kind != "image" {
            return Err("veoaifree-web supports image and video generation only".to_string());
        }
        let prompt = args.prompt.unwrap_or("");
        if prompt.trim().is_empty() {
            return Err("prompt is required".to_string());
        }
        let mut context = build_context(signal);
        let nonce = fetch_nonce(&mut context).await?;

        if kind == "image" {
            let aspect = map_aspect_ratio(args.size, "IMAGE_ASPECT_RATIO");
            let result = post_ajax(
                &mut context,
                &nonce,
                &[
                    ("promptIMG", prompt),
                    ("totalVariationsIMG", "1"),
                    ("aspectRatioIMG", &aspect),
                    ("actionType", "banan-image-generator"),
                ],
            )
            .await?;
            return parse_image_result(&result)
                .ok_or_else(|| format!("veoaifree image generation failed: {}", snippet(&result)));
        }

        let aspect = map_aspect_ratio(args.size, "VIDEO_ASPECT_RATIO");
        let gen_result = post_ajax(
            &mut context,
            &nonce,
            &[
                ("prompt", prompt),
                ("totalVariations", "1"),
                ("aspectRatio", &aspect),
                ("actionType", "full-video-generate"),
            ],
        )
        .await?;
        let scene_data = gen_result.trim().to_string();
        if scene_data.is_empty() || scene_data == "0" || scene_data.to_lowercase().contains("error") {
            return Err(format!("veoaifree video submit failed: {}", snippet(&gen_result)));
        }

        for poll in 0..MAX_POLLS {
            if self.is_aborted(&context) {
                return Err("aborted".to_string());
            }
            tokio::time::sleep(Duration::from_millis(POLL_INTERVAL_MS)).await;
            let poll_text = post_ajax(
                &mut context,
                &nonce,
                &[
                    ("sceneData", &scene_data),
                    ("actionType", "final-video-results"),
                ],
            )
            .await?;
            let poll_result = poll_text.trim();
            if poll_result.is_empty() || poll_result == "0" || poll_result.to_lowercase().contains("error") {
                continue;
            }
            let Some(url) = find_media_url(poll_result) else {
                continue;
            };
            let buffer = download_artifact_with_retry(&mut context, &url)
                .await
                .map_err(|e| e.message)?;
            tracing::info!(target: "VEOAI-FREE", "video ready after {} poll(s)", poll + 1);
            return Ok(vec![MediaItem::new_b64(
                BASE64_STANDARD.encode(&buffer),
                "video/mp4",
            )]);
        }
        Err("veoaifree video generation timed out after 10 minutes".to_string())
    }

    fn is_aborted(&self, context: &SessionContext) -> bool {
        context
            .signal
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Relaxed))
    }
}

/// `trimmed.slice(0, 120)` asal pada pesan gagal image/video submit.
fn snippet(text: &str) -> String {
    text.trim().chars().take(120).collect()
}

/// Parse hasil image asal: split `,` -> trim -> filter kosong -> URL bila
/// `^https?://` (case-insensitive) selainnya `{b64, mime: "image/png"}`.
/// `None` = cabang gagal asal (kosong/`"0"`/mengandung `error`).
pub fn parse_image_result(result: &str) -> Option<Vec<MediaItem>> {
    let trimmed = result.trim();
    if trimmed.is_empty() || trimmed == "0" || trimmed.to_lowercase().contains("error") {
        return None;
    }
    Some(
        trimmed
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| {
                if is_http_url(part) {
                    MediaItem::new_url(part.to_string())
                } else {
                    MediaItem::new_b64(part.to_string(), "image/png")
                }
            })
            .collect(),
    )
}

/// `/^https?:\/\//i` asal.
pub fn is_http_url(part: &str) -> bool {
    let lower = part.to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// URL media pertama pada hasil poll (split `[,\n]` asal, part yang cocok
/// `^https?://`).
pub fn find_media_url(poll_result: &str) -> Option<String> {
    poll_result
        .split([',', '\n'])
        .map(str::trim)
        .find(|part| is_http_url(part))
        .map(str::to_string)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for VeoAiFreeWebExecutor {
    async fn execute_streaming(
        &self,
        _req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // `execute()` asal tidak pernah menyentuh upstream; selalu 400.
        self.execute()
    }

    async fn execute_json(
        &self,
        _req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute()
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/veoaifree-web.js"
}
