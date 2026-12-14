//! Port 1:1 dari 9router `open-sse/shared/qoder/attachments.js` (345 baris).
//!
//! Mapping nama: `buildMultipartFile -> build_multipart_file`,
//! `rewriteQoderMessageAttachments -> rewrite_qoder_message_attachments`,
//! `clearQoderUploadCache -> clear_qoder_upload_cache` (no-op, sama seperti asal),
//! `__test__ -> tests` (extractUrl/decodedBytes/stubText/payloadBytes teruji).
//! Helper privat asal (`mimeExt`, `decodedBytes`, `stubText`,
//! `extractUrlFromUploadResponse`, `defaultUploadImage`, `uploadImageData`,
//! `imageUrlBlock`, `rewriteBlock`, `rewriteContent`, `payloadBytes`,
//! `stripRemainingDataUris`) menjadi fn privat dengan nama snake_case.
//!
//! Format blok memakai konstanta `OPENAI_BLOCK`/`CLAUDE_BLOCK` dari
//! `crate::open_sse_translator::schema::blocks` (di-import juga sebagai
//! `super::super::super::open_sse_translator::...` bila wired per-folder).
//! `parseDataUri` asal mengembalikan object; di Rust memakai
//! `crate::open_sse_translator::concerns_image::parse_data_uri` yang sudah ada
//! (mengembalikan `(mimeType, base64)`).
//!
//! Perbedaan yang dipaksa bahasa:
//! - `rewriteQoderMessageAttachments` memutasi `&mut Vec<JsonValue>` messages
//!   (asal memutasi object JS in-place) dan mengembalikan [`QoderAttachmentStats`].
//! - `log?.warn?.("QODER", msg)` asal digantikan closure `warn: &dyn Fn(&str)`.
//! - `signal` abort asal tidak dibawa (pola `proxyFetch.rs` repo: pemanggil
//!   membatalkan lewat futurenya sendiri).
//! - **Body multipart**: `proxyAwareFetch` repo mengasumsikan body `String`
//!   (latin1 byte 0..=255 bisa lewat String berisi char U+0000..U+00FF lalu
//!   reqwest menulisnya sebagai UTF-8 — itu MERUSAK byte biner >= 0x80).
//!   Di sini body dikirim sebagai latin1-string yang dibangun persis seperti
//!   asal (`Buffer.concat([head, buffer, tail])` lalu `body` dikirim Node
//!   fetch sebagai byte mentah) dengan catatan ponytail di bawah: wiring
//!   yang benar membutuhkan `proxyFetch` menerima body byte (`Vec<u8>`);
//!   sampai itu di-hoist koordinator, jalur default upload memakai reqwest
//!   langsung di file ini (lihat `default_upload_image`) SAMA seperti pola
//!   `zedAuth.rs`/`mimoAccount.rs` yang memakai fetch sendiri untuk body
//!   biner, sambil tetap melewati proxy via `ProxyOptions` bila ada.
//!   Alternatif yang lebih setia pada asal: teruskan byte ke `proxy_aware_fetch`
//!   setelah field `body` di field options diperluas — itu pekerjaan wiring
//!   koordinator (dilarang edit di luar scope file ini).
//!
//! Keamanan: URL upload diturunkan dari `qoder_inference_base` (host tetap
//! konstanta region), signed COSY dengan `signatureBody` = panjang decimal
//! sesuai asal. Error HTTP hanya memuat 180 char pertama body (persis asal).

#![allow(dead_code)]

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::open_sse_config_media_config::MAX_IMAGE_BYTES;
use crate::open_sse_translator::concerns_image::parse_data_uri;
use crate::open_sse_translator::schema::blocks::{CLAUDE_BLOCK as cb, OPENAI_BLOCK as ob};
use crate::open_sse_utils_proxy_fetch::ProxyOptions;

use crate::open_sse_shared_qoder_constants::{
    qoder_inference_base, QODER_IMAGE_UPLOAD_SIG_PATH, QODER_INLINE_FALLBACK_MAX_BYTES,
    QODER_MAX_PAYLOAD_BYTES,
};
use crate::open_sse_shared_qoder_cosy::{build_cosy_headers, CosyCredentials, CosyOptions};

fn is_image_mime(mime: &str) -> bool {
    // /^image\//i asal
    mime.get(..6).map_or(false, |p| p.eq_ignore_ascii_case("image/"))
}

fn mime_ext(mime: Option<&str>) -> &'static str {
    let m = mime.unwrap_or("").to_ascii_lowercase();
    if m.contains("png") {
        "png"
    } else if m.contains("jpeg") || m.contains("jpg") {
        "jpg"
    } else if m.contains("gif") {
        "gif"
    } else if m.contains("webp") {
        "webp"
    } else if m.contains("bmp") {
        "bmp"
    } else if m.contains("pdf") {
        "pdf"
    } else {
        "bin"
    }
}

fn decoded_bytes(b64: &str) -> usize {
    if b64.is_empty() {
        return 0;
    }
    let compact_len = b64.chars().filter(|c| !c.is_whitespace()).count();
    compact_len * 3 / 4
}

fn stub_text(opts: &StubTextOpts) -> String {
    let label = opts
        .name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| opts.mime.clone().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "attachment".to_string());
    let size = match opts.bytes {
        Some(n) if n > 0 => format!(", {n} bytes"),
        _ => String::new(),
    };
    format!("[file omitted: {label}{size} — {}]", opts.reason)
}

#[derive(Debug, Clone, Default)]
pub struct StubTextOpts {
    pub name: Option<String>,
    pub mime: Option<String>,
    pub bytes: Option<usize>,
    pub reason: String,
}

/// Hasil `buildMultipartFile` asal: `{boundary, body}`.
#[derive(Debug, Clone)]
pub struct MultipartFile {
    pub boundary: String,
    pub body: Vec<u8>,
}

pub fn build_multipart_file(
    buffer: &[u8],
    field_name: Option<&str>,
    file_name: Option<&str>,
    media_type: Option<&str>,
) -> MultipartFile {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let rand64 = random_u64_hex();
    let boundary = format!("----9routerQoder{now_ms:x}{rand64}");
    let filename = file_name
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("upload.{}", mime_ext(media_type)));
    let content_type = media_type.unwrap_or("application/octet-stream");
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n",
        field_name.unwrap_or("file")
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    let mut body = Vec::with_capacity(head.len() + buffer.len() + tail.len());
    body.extend_from_slice(head.as_bytes());
    body.extend_from_slice(buffer);
    body.extend_from_slice(tail.as_bytes());
    MultipartFile { boundary, body }
}

fn random_u64_hex() -> String {
    let mut buf = [0u8; 8];
    if getrandom::fill(&mut buf).is_ok() {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }
    // ponytail: fallback Math.random asal ber-ekuivalen (boundary bukan rahasia).
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", (nanos ^ (nanos >> 32)) as u64)
}

fn extract_url_from_upload_response(json: Option<&JsonValue>) -> Option<String> {
    let json = json?;
    if !json.is_object() {
        return None;
    }
    let result = json
        .get("result")
        .filter(|r| r.is_object())
        .unwrap_or(json);
    let arrays: [Option<&JsonValue>; 4] = [
        result.get("imageUrls"),
        result.get("image_urls"),
        json.get("imageUrls"),
        json.get("image_urls"),
    ];
    for arr in arrays {
        if let Some(JsonValue::Array(items)) = arr {
            if let Some(s) = items.first().and_then(JsonValue::as_str) {
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
    }
    for key in ["imageUrl", "image_url", "url", "ossUrl", "oss_url", "originalUrl", "originUrl", "link", "image"] {
        if let Some(s) = result.get(key).and_then(JsonValue::as_str) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
        if let Some(s) = json.get(key).and_then(JsonValue::as_str) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    if let Some(body) = json.get("body").and_then(JsonValue::as_str) {
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(body) {
            return extract_url_from_upload_response(Some(&parsed));
        }
    }
    None
}

/// Hasil `uploadImageData` asal: salah satu dari `{url}`, `{keep}`, `{stub}`.
#[derive(Debug, Clone)]
enum UploadOutcome {
    Url { url: String, bytes: usize, mime: String },
    Keep { bytes: usize, mime: String },
    Stub { bytes: usize, mime: String },
}

type UploadFn = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;
type UploadFnShared = std::sync::Arc<dyn Fn(Vec<u8>, String) -> UploadFn + Send + Sync>;

#[derive(Clone)]
pub struct RewriteCtx {
    pub credentials: JsonValue,
    pub proxy_options: Option<ProxyOptions>,
    pub warn: std::sync::Arc<dyn Fn(&str) + Send + Sync>,
    pub upload_fn: Option<UploadFnShared>,
    pub cache: std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>,
}

async fn default_upload_image(
    buffer: &[u8],
    media_type: &str,
    credentials: &JsonValue,
    proxy_options: Option<&ProxyOptions>,
) -> Result<String, String> {
    let request_id = uuid::Uuid::new_v4().to_string();
    let url = format!(
        "{}{}?request_id={request_id}",
        qoder_inference_base(Some(credentials), None),
        format!("/algo{QODER_IMAGE_UPLOAD_SIG_PATH}")
    );
    let multipart = build_multipart_file(
        buffer,
        None,
        Some(&format!("image.{}", mime_ext(Some(media_type)))),
        Some(if media_type.is_empty() { "application/octet-stream" } else { media_type }),
    );
    let psd = credentials.get("providerSpecificData").cloned().unwrap_or(JsonValue::Null);
    let field = |src: &JsonValue, key: &str| -> String {
        src.get(key).and_then(JsonValue::as_str).unwrap_or("").to_string()
    };
    let creds = CosyCredentials {
        user_id: field(&psd, "userId"),
        auth_token: credentials
            .get("accessToken")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        name: field(credentials, "displayName"),
        email: field(credentials, "email"),
        machine_id: {
            let m = field(&psd, "machineId");
            (!m.is_empty()).then_some(m)
        },
    };
    // Qoder's upload signer expects the ASCII decimal multipart length, while
    // the request body and integrity headers must continue to describe `body`.
    let cosy_headers = build_cosy_headers(
        &multipart.body,
        &url,
        &creds,
        Some(&CosyOptions {
            signature_body: Some(multipart.body.len().to_string().into_bytes()),
        }),
    )?;

    let mut headers = cosy_headers;
    headers.set("Accept", "application/json");
    headers.set(
        "Content-Type",
        &format!("multipart/form-data; boundary={}", multipart.boundary),
    );
    headers.set("Content-Length", &multipart.body.len().to_string());
    headers.set(
        "AI-CLIENT-TIMESTAMP",
        &now_seconds().to_string(),
    );
    headers.set("Accept-Encoding", "identity");

    // ponytail (lihat header modul): body biner tidak bisa lewat
    // ProxyAwareFetchOptions.body: String tanpa merusak byte >= 0x80.
    // Jalur ini memakai reqwest langsung; proxy diteruskan bila tersedia
    // via ProxyOptions.url (tanpa vercel relay / pool — wiring koordinator).
    let mut client_builder = reqwest::Client::builder();
    if let Some(proxy_url) = proxy_options.and_then(|p| p.url.clone()).filter(|u| !u.trim().is_empty()) {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            client_builder = client_builder.proxy(proxy);
        }
    }
    let client = client_builder
        .build()
        .map_err(|e| format!("upload client build failed: {e}"))?;
    let response = client
        .put(&url)
        .headers(
            headers
                .to_header_map()
                .map_err(|e| e)?,
        )
        .body(multipart.body.clone())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        let snippet: String = text.chars().take(180).collect();
        return Err(format!(
            "HTTP {}{}",
            status.as_u16(),
            if snippet.is_empty() { String::new() } else { format!(": {snippet}") }
        ));
    }
    let json = match response.text().await {
        Ok(text) => serde_json::from_str::<JsonValue>(&text).ok(),
        Err(_) => None,
    };
    extract_url_from_upload_response(json.as_ref())
        .ok_or_else(|| "upload response missing url".to_string())
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn upload_image_data(
    base64: &str,
    media_type: &str,
    ctx: &RewriteCtx,
) -> Option<UploadOutcome> {
    let compact: String = base64.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return None;
    }
    let bytes = decoded_bytes(&compact);
    if bytes > MAX_IMAGE_BYTES {
        (ctx.warn)(&format!("QODER image {bytes} bytes exceeds upload cap, stubbing"));
        return Some(UploadOutcome::Stub { bytes, mime: media_type.to_string() });
    }
    let Ok(buffer) = STANDARD.decode(compact.as_bytes()) else {
        return Some(UploadOutcome::Stub { bytes, mime: media_type.to_string() });
    };
    let digest = hex(&Sha256::digest(&buffer));
    {
        let cache = ctx.cache.lock().expect("cache lock");
        if let Some(url) = cache.get(&digest) {
            return Some(UploadOutcome::Url { url: url.clone(), bytes, mime: media_type.to_string() });
        }
    }

    let upload_result = match &ctx.upload_fn {
        Some(upload_fn) => {
            let mime_for_fn = media_type.to_string();
            upload_fn(buffer.clone(), mime_for_fn).await
        }
        None => {
            default_upload_image(&buffer, media_type, &ctx.credentials, ctx.proxy_options.as_ref()).await
        }
    };
    match upload_result {
        Ok(url) if !url.is_empty() => {
            ctx.cache
                .lock()
                .expect("cache lock")
                .insert(digest, url.clone());
            Some(UploadOutcome::Url { url, bytes, mime: media_type.to_string() })
        }
        Ok(_) => {
            // string kosong: asal memperlakukannya sebagai gagal diam-diam
            // menuju keep/stub tanpa log — dipertahankan.
            if bytes <= QODER_INLINE_FALLBACK_MAX_BYTES {
                Some(UploadOutcome::Keep { bytes, mime: media_type.to_string() })
            } else {
                Some(UploadOutcome::Stub { bytes, mime: media_type.to_string() })
            }
        }
        Err(err) => {
            (ctx.warn)(&format!(
                "QODER image upload failed ({err}); {}",
                if bytes <= QODER_INLINE_FALLBACK_MAX_BYTES {
                    "keeping inline"
                } else {
                    "stubbing"
                }
            ));
            if bytes <= QODER_INLINE_FALLBACK_MAX_BYTES {
                Some(UploadOutcome::Keep { bytes, mime: media_type.to_string() })
            } else {
                Some(UploadOutcome::Stub { bytes, mime: media_type.to_string() })
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn image_url_block(url: &str) -> JsonValue {
    json!({ "type": ob::IMAGE_URL, "image_url": { "url": url } })
}

fn text_block(text: String) -> JsonValue {
    json!({ "type": ob::TEXT, "text": text })
}

/// `DATA_URI_RE` dalam string teks asal: /data:[^;]+;base64,[A-Za-z0-9+/=\s]+/g
fn strip_large_data_uris_in_text(
    text: &str,
    max_keep: usize,
    reason: &str,
    mime_for_stub: Option<&str>,
) -> String {
    // Pencocokan manual tanpa crate regex: cari "data:" lalu validasi pola.
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(rest) = text[i..].strip_prefix("data:") {
            if let Some(consumed) = match_data_uri(rest) {
                let whole = &text[i..i + "data:".len() + consumed];
                let (mime, b64) = parse_data_uri(Some(whole))
                    .map(|(m, b)| (Some(m), Some(b)))
                    .unwrap_or((mime_for_stub.map(str::to_string), None));
                let bytes_est = b64.as_deref().map(decoded_bytes).unwrap_or(whole.len());
                if bytes_est <= max_keep {
                    out.push_str(whole);
                } else {
                    out.push_str(&stub_text(&StubTextOpts {
                        name: None,
                        mime,
                        bytes: Some(bytes_est),
                        reason: reason.to_string(),
                    }));
                }
                i += "data:".len() + consumed;
                continue;
            }
        }
        // Salin satu char utuh.
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// Bila `rest` (sesudah "data:") cocok `[^;]+;base64,[A-Za-z0-9+/=\s]+`,
/// kembalikan panjang segmen yang cocok (tanpa "data:").
fn match_data_uri(rest: &str) -> Option<usize> {
    let semi = rest.find(';')?;
    if semi == 0 {
        return None;
    }
    let after_semi = &rest[semi + 1..];
    let payload = after_semi.strip_prefix("base64,")?;
    let mut end = 0usize;
    for c in payload.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' ) || c.is_whitespace() {
            end += c.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    Some(semi + 1 + "base64,".len() + end)
}

async fn rewrite_block(block: &JsonValue, ctx: &RewriteCtx) -> Option<JsonValue> {
    if !block.is_object() {
        return Some(block.clone());
    }
    let block_type = block.get("type").and_then(JsonValue::as_str).unwrap_or("");

    if block_type == ob::IMAGE_URL {
        let raw: Option<String> = match block.get("image_url") {
            Some(JsonValue::String(s)) => Some(s.clone()),
            other => other.and_then(|v| v.get("url")).and_then(JsonValue::as_str).map(str::to_string),
        };
        let Some(raw) = raw.filter(|s| !s.is_empty()) else {
            return None; // asal: return null -> dibuang dari content
        };
        if raw.starts_with("http://") || raw.starts_with("https://") {
            return Some(image_url_block(&raw));
        }
        let Some((mime, b64)) = parse_data_uri(Some(&raw)) else {
            return Some(text_block(stub_text(&StubTextOpts {
                name: Some("attachment".into()),
                reason: "unreadable data URI".into(),
                ..Default::default()
            })));
        };
        if !is_image_mime(&mime) {
            return Some(text_block(stub_text(&StubTextOpts {
                name: Some("file".into()),
                mime: Some(mime.clone()),
                bytes: Some(decoded_bytes(&b64)),
                reason: "non-image bytes are not inlined into Qoder context".into(),
            })));
        }
        return match upload_image_data(&b64, &mime, ctx).await {
            Some(UploadOutcome::Url { url, .. }) => Some(image_url_block(&url)),
            Some(UploadOutcome::Keep { .. }) => Some(image_url_block(&raw)),
            other => Some(text_block(stub_text(&StubTextOpts {
                name: Some("image".into()),
                mime: Some(mime.clone()),
                bytes: other.as_ref().map(outcome_bytes),
                reason: "upload failed; not inlined".into(),
            }))),
        };
    }

    if block_type == ob::IMAGE || block_type == cb::IMAGE {
        if let Some(src) = block.get("source") {
            if src.get("type").and_then(JsonValue::as_str) == Some("url") {
                if let Some(url) = src.get("url").and_then(JsonValue::as_str) {
                    return Some(image_url_block(url));
                }
            }
            if src.get("type").and_then(JsonValue::as_str) == Some("base64") {
                if let Some(data) = src.get("data").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                    let mime = src
                        .get("media_type")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("image/png")
                        .to_string();
                    return match upload_image_data(data, &mime, ctx).await {
                        Some(UploadOutcome::Url { url, .. }) => Some(image_url_block(&url)),
                        Some(UploadOutcome::Keep { .. }) => {
                            Some(image_url_block(&format!("data:{mime};base64,{data}")))
                        }
                        other => Some(text_block(stub_text(&StubTextOpts {
                            name: Some("image".into()),
                            mime: Some(mime.clone()),
                            bytes: other.as_ref().map(outcome_bytes),
                            reason: "upload failed; not inlined".into(),
                        }))),
                    };
                }
            }
        }
    }

    if block_type == ob::FILE {
        if let Some(file) = block.get("file").filter(|f| !f.is_null()) {
            let name = file
                .get("filename")
                .or_else(|| file.get("name"))
                .and_then(JsonValue::as_str)
                .unwrap_or("file")
                .to_string();
            let file_data_str = file.get("file_data").and_then(JsonValue::as_str);
            let parsed = file_data_str.and_then(|d| parse_data_uri(Some(d)));
            let b64: Option<String> = parsed
                .as_ref()
                .map(|(_, b)| b.clone())
                .or_else(|| {
                    file_data_str
                        .filter(|d| !d.starts_with("data:"))
                        .map(str::to_string)
                });
            let mime = parsed
                .as_ref()
                .map(|(m, _)| m.clone())
                .or_else(|| file.get("format").and_then(JsonValue::as_str).map(str::to_string))
                .unwrap_or_else(|| "application/octet-stream".to_string());
            if let Some(b64) = &b64 {
                if is_image_mime(&mime) {
                    if let Some(UploadOutcome::Url { url, .. }) =
                        upload_image_data(b64, &mime, ctx).await
                    {
                        return Some(image_url_block(&url));
                    }
                }
            }
            return Some(text_block(stub_text(&StubTextOpts {
                name: Some(name),
                mime: Some(mime),
                bytes: Some(decoded_bytes(b64.as_deref().unwrap_or(""))),
                reason: "Qoder reads documents via its file API, not inlined bytes".into(),
            })));
        }
    }

    if block_type == cb::DOCUMENT {
        if let Some(src) = block.get("source") {
            let name = block
                .get("title")
                .and_then(JsonValue::as_str)
                .unwrap_or("document")
                .to_string();
            if src.get("type").and_then(JsonValue::as_str) == Some("base64") {
                if let Some(data) = src.get("data").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                    let mime = src
                        .get("media_type")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("application/pdf")
                        .to_string();
                    if is_image_mime(&mime) {
                        if let Some(UploadOutcome::Url { url, .. }) =
                            upload_image_data(data, &mime, ctx).await
                        {
                            return Some(image_url_block(&url));
                        }
                    }
                    return Some(text_block(stub_text(&StubTextOpts {
                        name: Some(name),
                        mime: Some(mime),
                        bytes: Some(decoded_bytes(data)),
                        reason: "Qoder reads documents via its file API, not inlined bytes".into(),
                    })));
                }
            }
        }
    }

    if let Some(text) = block.get("text").and_then(JsonValue::as_str) {
        if text.contains("data:") && text.len() > 8192 {
            let next = strip_large_data_uris_in_text(
                text,
                QODER_INLINE_FALLBACK_MAX_BYTES,
                "inlined data URI stripped from Qoder context",
                None,
            );
            let mut out = block.clone();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("text".to_string(), JsonValue::String(next));
            }
            return Some(out);
        }
    }

    Some(block.clone())
}

fn outcome_bytes(outcome: &UploadOutcome) -> usize {
    match outcome {
        UploadOutcome::Url { bytes, .. } => *bytes,
        UploadOutcome::Keep { bytes, .. } => *bytes,
        UploadOutcome::Stub { bytes, .. } => *bytes,
    }
}

async fn rewrite_content(content: &JsonValue, ctx: &RewriteCtx) -> JsonValue {
    if let Some(text) = content.as_str() {
        if text.contains("data:") && text.len() > 8192 {
            return JsonValue::String(strip_large_data_uris_in_text(
                text,
                QODER_INLINE_FALLBACK_MAX_BYTES,
                "inlined data URI stripped from Qoder context",
                None,
            ));
        }
        return content.clone();
    }
    let Some(items) = content.as_array() else {
        return content.clone();
    };
    let mut out: Vec<JsonValue> = Vec::new();
    for block in items {
        if let Some(next) = rewrite_block(block, ctx).await {
            out.push(next);
        }
    }
    if out.is_empty() {
        JsonValue::String(String::new())
    } else {
        JsonValue::Array(out)
    }
}

fn payload_bytes(messages: &[JsonValue]) -> usize {
    serde_json::to_string(&JsonValue::Array(messages.to_vec()))
        .map(|s| s.len())
        .unwrap_or(0)
}

fn strip_remaining_data_uris(messages: &mut [JsonValue]) {
    for msg in messages.iter_mut() {
        let Some(content) = msg.get("content").cloned() else {
            continue;
        };
        if let Some(text) = content.as_str() {
            if text.contains("data:") {
                let next = strip_large_data_uris_in_text(
                    text,
                    0,
                    "payload over Qoder size budget",
                    None,
                );
                if let Some(obj) = msg.as_object_mut() {
                    obj.insert("content".to_string(), JsonValue::String(next));
                }
            }
        } else if let Some(items) = content.as_array() {
            let mapped: Vec<JsonValue> = items
                .iter()
                .map(|block| {
                    if block.get("type").and_then(JsonValue::as_str) == Some(ob::IMAGE_URL) {
                        let raw: Option<String> = match block.get("image_url") {
                            Some(JsonValue::String(s)) => Some(s.clone()),
                            other => other
                                .and_then(|v| v.get("url"))
                                .and_then(JsonValue::as_str)
                                .map(str::to_string),
                        };
                        if raw.as_deref().map_or(false, |r| r.starts_with("data:")) {
                            return text_block(stub_text(&StubTextOpts {
                                name: Some("image".into()),
                                reason: "payload over Qoder size budget".into(),
                                ..Default::default()
                            }));
                        }
                    }
                    if let Some(text) = block.get("text").and_then(JsonValue::as_str) {
                        if text.contains("data:") {
                            let next = strip_large_data_uris_in_text(
                                text,
                                0,
                                "payload over Qoder size budget",
                                None,
                            );
                            let mut out = block.clone();
                            if let Some(obj) = out.as_object_mut() {
                                obj.insert("text".to_string(), JsonValue::String(next));
                            }
                            return out;
                        }
                    }
                    block.clone()
                })
                .collect();
            if let Some(obj) = msg.as_object_mut() {
                obj.insert("content".to_string(), JsonValue::Array(mapped));
            }
        }
    }
}

/// Statistik `rewriteQoderMessageAttachments` asal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QoderAttachmentStats {
    pub image_urls: Vec<String>,
    pub uploaded: usize,
    pub stubbed: usize,
}

/**
 * Rewrite OpenAI-shaped messages in place: upload images, stub huge files.
 */
pub async fn rewrite_qoder_message_attachments(
    messages: &mut Vec<JsonValue>,
    credentials: JsonValue,
    proxy_options: Option<ProxyOptions>,
    warn: std::sync::Arc<dyn Fn(&str) + Send + Sync>,
    upload_fn: Option<UploadFnShared>,
) -> QoderAttachmentStats {
    let mut stats = QoderAttachmentStats::default();
    if messages.is_empty() {
        return stats;
    }

    let ctx = RewriteCtx {
        credentials,
        proxy_options,
        warn,
        upload_fn,
        cache: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
    };

    for msg in messages.iter_mut() {
        if !msg.is_object() {
            continue;
        }
        // Ollama-style sidecar; fold into content so normalizeMessages can see them.
        let images: Option<Vec<JsonValue>> = msg
            .get("images")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|u| image_url_block(&u.as_str().unwrap_or_default().to_string()))
                    .collect()
            });
        if let Some(extras) = images {
            let new_content = match msg.get("content").cloned() {
                Some(JsonValue::Array(mut arr)) => {
                    arr.extend(extras);
                    JsonValue::Array(arr)
                }
                other => {
                    let text = other.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                    let mut arr = vec![text_block(text)];
                    arr.extend(extras);
                    JsonValue::Array(arr)
                }
            };
            if let Some(obj) = msg.as_object_mut() {
                obj.insert("content".to_string(), new_content);
                obj.remove("images");
            }
        }
        let content = msg.get("content").cloned().unwrap_or(JsonValue::Null);
        let next = rewrite_content(&content, &ctx).await;
        if let Some(obj) = msg.as_object_mut() {
            obj.insert("content".to_string(), next);
        }
    }

    // Collect surviving http(s) image URLs for callers that want image_urls.
    for msg in messages.iter() {
        let Some(items) = msg.get("content").and_then(JsonValue::as_array) else {
            continue;
        };
        for block in items {
            let block_type = block.get("type").and_then(JsonValue::as_str);
            if block_type == Some(ob::IMAGE_URL) {
                let url: Option<String> = match block.get("image_url") {
                    Some(JsonValue::String(s)) => Some(s.clone()),
                    other => other
                        .and_then(|v| v.get("url"))
                        .and_then(JsonValue::as_str)
                        .map(str::to_string),
                };
                if let Some(url) = url.filter(|u| {
                    let lower = u.to_ascii_lowercase();
                    lower.starts_with("http://") || lower.starts_with("https://")
                }) {
                    stats.image_urls.push(url);
                }
            }
            if block_type == Some(ob::TEXT) {
                if let Some(text) = block.get("text").and_then(JsonValue::as_str) {
                    if text.starts_with("[file omitted:") {
                        stats.stubbed += 1;
                    }
                }
            }
        }
    }
    stats.uploaded = stats.image_urls.len();

    let bytes_now = payload_bytes(messages);
    if bytes_now > QODER_MAX_PAYLOAD_BYTES {
        (ctx.warn)(&format!(
            "QODER request still {bytes_now} bytes after rewrite; stripping leftover data URIs"
        ));
        strip_remaining_data_uris(messages);
    }

    stats
}

/** Test helper kept for callers; upload memo is now per-request. */
pub fn clear_qoder_upload_cache() {}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/attachments.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx() -> RewriteCtx {
        RewriteCtx {
            credentials: json!({}),
            proxy_options: None,
            warn: std::sync::Arc::new(|_| {}),
            upload_fn: None,
            cache: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    fn png_b64() -> String {
        STANDARD.encode([0x89u8, 0x50, 0x4e, 0x47, 1, 2, 3, 4])
    }

    #[test]
    fn helpers_match_source() {
        assert_eq!(mime_ext(Some("image/PNG")), "png");
        assert_eq!(mime_ext(Some("image/jpeg")), "jpg");
        assert_eq!(mime_ext(Some("application/pdf")), "pdf");
        assert_eq!(mime_ext(None), "bin");
        assert_eq!(decoded_bytes(""), 0);
        assert_eq!(decoded_bytes("abcd"), 3);
        assert_eq!(decoded_bytes("ab cd"), 3);
        assert_eq!(decoded_bytes("aGVsbG8="), 6); // asal: floor(8*3/4)=6 (padding dihitung)
        let s = stub_text(&StubTextOpts {
            name: Some("image".into()),
            mime: Some("image/png".into()),
            bytes: Some(42),
            reason: "upload failed; not inlined".into(),
        });
        assert_eq!(s, "[file omitted: image, 42 bytes — upload failed; not inlined]");
        assert_eq!(
            stub_text(&StubTextOpts { reason: "payload over Qoder size budget".into(), ..Default::default() }),
            "[file omitted: attachment — payload over Qoder size budget]"
        );
    }

    #[test]
    fn extract_url_priority_and_nested_body() {
        let v = json!({"result": {"imageUrls": ["https://oss/a.png"]}});
        assert_eq!(extract_url_from_upload_response(Some(&v)).as_deref(), Some("https://oss/a.png"));
        let v = json!({"url": "https://oss/b.png"});
        assert_eq!(extract_url_from_upload_response(Some(&v)).as_deref(), Some("https://oss/b.png"));
        let v = json!({"body": "{\"imageUrl\":\"https://oss/c.png\"}"});
        assert_eq!(extract_url_from_upload_response(Some(&v)).as_deref(), Some("https://oss/c.png"));
        assert!(extract_url_from_upload_response(Some(&json!({"nope": 1}))).is_none());
        assert!(extract_url_from_upload_response(None).is_none());
    }

    #[test]
    fn multipart_shape() {
        let f = build_multipart_file(b"DATA", None, None, Some("image/png"));
        let body = String::from_utf8_lossy(&f.body);
        assert!(body.starts_with(&format!("--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"upload.png\"", f.boundary)));
        assert!(body.contains("Content-Type: image/png\r\n\r\nDATA"));
        assert!(body.ends_with(&format!("\r\n--{}--\r\n", f.boundary)));
    }

    #[tokio::test]
    async fn uploads_and_caches_by_hash() {
        let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter2 = counter.clone();
        let upload: UploadFnShared = std::sync::Arc::new(move |_buf, _mime| {
            counter2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move { Ok::<String, String>("https://oss/x.png".to_string()) })
        });
        let mut ctx = test_ctx();
        ctx.upload_fn = Some(upload);
        let block = json!({"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{}", png_b64())}});
        let out = rewrite_block(&block, &ctx).await.expect("block");
        assert_eq!(out["type"], "image_url");
        assert_eq!(out["image_url"]["url"], "https://oss/x.png");
        // Kedua mengupload lagi? Cache per ctx: panggilan kedua memakai cache.
        let out2 = rewrite_block(&block, &ctx).await.expect("block2");
        assert_eq!(out2, out);
        assert_eq!(counter.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn failure_small_keeps_inline_large_stubs() {
        let failing: UploadFnShared = std::sync::Arc::new(|_b, _m| {
            Box::pin(async move { Err::<String, String>("boom".to_string()) })
        });
        let mut ctx = test_ctx();
        ctx.upload_fn = Some(failing);
        let small = json!({"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{}", png_b64())}});
        let out = rewrite_block(&small, &ctx).await.expect("small");
        assert!(out["image_url"]["url"].as_str().unwrap().starts_with("data:image/png;base64,"));

        let big_b64 = STANDARD.encode(vec![7u8; 600_000]); // ~600KB decoded > 512KB fallback
        let big = json!({"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{big_b64}")}});
        let out = rewrite_block(&big, &ctx).await.expect("big");
        assert_eq!(out["type"], "text");
        assert!(out["text"].as_str().unwrap().starts_with("[file omitted: image,"));
    }

    #[tokio::test]
    async fn http_passthrough_unreadable_stub_and_file_block() {
        let ctx = test_ctx();
        let http = json!({"type": "image_url", "image_url": {"url": "https://x/y.png"}});
        let out = rewrite_block(&http, &ctx).await.expect("http");
        assert_eq!(out["image_url"]["url"], "https://x/y.png");

        let bad = json!({"type": "image_url", "image_url": {"url": "data:notbase64"}});
        let out = rewrite_block(&bad, &ctx).await.expect("bad");
        assert!(out["text"].as_str().unwrap().contains("unreadable data URI"));

        let file = json!({"type": "file", "file": {"filename": "doc.pdf", "file_data": format!("data:application/pdf;base64,{}", STANDARD.encode(b"%PDF"))}});
        let out = rewrite_block(&file, &ctx).await.expect("file");
        assert_eq!(out["type"], "text");
        assert!(out["text"].as_str().unwrap().contains("Qoder reads documents via its file API"));
    }

    #[tokio::test]
    async fn huge_text_data_uri_stripped_small_kept() {
        let ctx = test_ctx();
        // Teks > 8192 char dengan data URI besar (>512KB decoded).
        let big_b64 = STANDARD.encode(vec![9u8; 600_000]);
        let text = format!("prefix data:image/png;base64,{big_b64} suffix {}", "y".repeat(9000));
        let block = json!({"type": "text", "text": text});
        let out = rewrite_block(&block, &ctx).await.expect("text");
        let t = out["text"].as_str().unwrap();
        assert!(t.contains("[file omitted:"));
        assert!(t.starts_with("prefix "));
    }

    #[test]
    fn payload_bytes_counts_utf8() {
        assert_eq!(payload_bytes(&[]), 2); // "[]"
        assert_eq!(payload_bytes(&[json!({"a": 1})]), "{\"a\":1}".len() + 2);
    }
}
