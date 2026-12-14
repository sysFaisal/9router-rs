//! Port dari 9router `open-sse/translator/concerns/prefetch.js` (97 baris).
//! Mapping nama JS->Rust: `prefetchRemoteImages` -> `prefetch_remote_images`,
//! `collectImageRefs` -> `ImageRef` (index-path ke target mutasi),
//! `isRemoteUrl` -> `is_remote_url`, `TARGETS_NEED_BASE64` -> [`TARGETS_NEED_BASE64`].
//!
//! Dependensi asal: `FORMATS` (`../formats.js`) dan
//! `fetchImageAsBase64`/`parseDataUri` (`./image.js`) — di Rust
//! `crate::open_sse_translator::concerns_image::fetch_image_as_base64` dan
//! `parse_data_uri` (path persis di `translator/index.rs`).
//!
//! Perbedaan yang dipaksa bahasa:
//! - Accessor `{get,set}` JS tidak bisa disimpan sebagai closure pengubah
//!   borrowed body sambil di-await berurutan; di sini refs disimpan sebagai
//!   path indeks ke posisi mutasi di body (`ImageRef::OpenAi{msg,block}` dst)
//!   dan url dibaca ulang dari body saat iterasi. Urutan fetch dan titik
//!   mutasi persis asal.
//! - Mutasi `delete part.fileData` + `inlineData{mimeType,data}` dan
//!   `source = {type:"base64", media_type, data}` persis asal; `data` =
//!   bagian setelah koma pertama data URI (`fetched.url.split(",")[1]`).
//! - Fetch gagal (`None`) -> skip ref itu, lanjut ref lain (asal `continue`),
//!   bukan membatalkan semua. `parse_data_uri(url)` Some -> skip (sudah inline).

use serde_json::Value as JsonValue;

use crate::open_sse_translator::concerns_image::{
    fetch_image_as_base64, parse_data_uri, FetchImageOptions,
};
use crate::open_sse_translator::formats::FORMATS;

/// `TARGETS_NEED_BASE64` asal: target yang butuh gambar inline base64.
fn targets_need_base64(target_format: &str) -> bool {
    matches!(
        target_format,
        FORMATS::GEMINI
            | FORMATS::GEMINI_CLI
            | FORMATS::VERTEX
            | FORMATS::ANTIGRAVITY
            | FORMATS::OLLAMA
            | FORMATS::KIRO
            | FORMATS::COMMANDCODE
    )
}

fn is_remote_url(url: Option<&str>) -> bool {
    url.is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
}

/// Posisi mutasi satu ref gambar remote di dalam body (padanan `{get,set}`/
/// `{part}`/`{claudeBlock}` JS asal).
#[derive(Debug, Clone, Copy)]
enum ImageRef {
    /// `messages[msg].content[block]` dengan `image_url` string atau objek `{url}`.
    OpenAi { msg: usize, block: usize },
    /// `contents[c].parts[p].fileData.fileUri` (gemini/antigravity).
    Gemini { content: usize, part: usize },
    /// `messages[msg].content[block].source.url` (claude).
    Claude { msg: usize, block: usize },
}

impl ImageRef {
    fn get_url<'a>(self, body: &'a JsonValue, source_format: &str) -> Option<&'a str> {
        match self {
            ImageRef::OpenAi { msg, block } => {
                let iu = body
                    .get("messages")?
                    .get(msg)?
                    .get("content")?
                    .get(block)?
                    .get("image_url")?;
                iu.as_str().or_else(|| iu.get("url").and_then(JsonValue::as_str))
            }
            ImageRef::Gemini { content, part } => {
                let parts = gemini_contents(body, source_format)?;
                parts.get(content)?.get("parts")?.get(part)?.get("fileData")?.get("fileUri")?.as_str()
            }
            ImageRef::Claude { msg, block } => body
                .get("messages")?
                .get(msg)?
                .get("content")?
                .get(block)?
                .get("source")?
                .get("url")?
                .as_str(),
        }
    }
}

/// Array contents sesuai sourceFormat (antigravity membaca `body.request.contents`).
fn gemini_contents<'a>(body: &'a JsonValue, source_format: &str) -> Option<&'a JsonValue> {
    if source_format == FORMATS::ANTIGRAVITY {
        body.get("request")?.get("contents")
    } else {
        body.get("contents")
    }
}

/// `collectImageRefs(body, sourceFormat)` — kumpulkan posisi semua ref gambar
/// remote di body source-format. Mutasi dilakukan pemanggil lewat path ref.
fn collect_image_refs(body: &JsonValue, source_format: &str) -> Vec<ImageRef> {
    let mut refs: Vec<ImageRef> = Vec::new();
    let push_openai = |messages: Option<&JsonValue>, refs: &mut Vec<ImageRef>| {
        let Some(messages) = messages.and_then(JsonValue::as_array) else {
            return;
        };
        for (mi, msg) in messages.iter().enumerate() {
            let Some(content) = msg.get("content").and_then(JsonValue::as_array) else {
                continue;
            };
            for (bi, block) in content.iter().enumerate() {
                if block.get("type").and_then(JsonValue::as_str) != Some("image_url") {
                    continue;
                }
                let url = block
                    .get("image_url")
                    .and_then(|iu| iu.as_str().or_else(|| iu.get("url").and_then(JsonValue::as_str)));
                if is_remote_url(url) {
                    refs.push(ImageRef::OpenAi { msg: mi, block: bi });
                }
            }
        }
    };
    let push_gemini = |contents: Option<&JsonValue>, refs: &mut Vec<ImageRef>| {
        let Some(contents) = contents.and_then(JsonValue::as_array) else {
            return;
        };
        for (ci, c) in contents.iter().enumerate() {
            let Some(parts) = c.get("parts").and_then(JsonValue::as_array) else {
                continue;
            };
            for (pi, p) in parts.iter().enumerate() {
                let uri = p.get("fileData").and_then(|d| d.get("fileUri")).and_then(JsonValue::as_str);
                if is_remote_url(uri) {
                    refs.push(ImageRef::Gemini { content: ci, part: pi });
                }
            }
        }
    };

    match source_format {
        FORMATS::OPENAI | FORMATS::OLLAMA | FORMATS::KIRO | FORMATS::CURSOR | FORMATS::COMMANDCODE => {
            push_openai(body.get("messages"), &mut refs);
        }
        FORMATS::CLAUDE => {
            if let Some(messages) = body.get("messages").and_then(JsonValue::as_array) {
                for (mi, msg) in messages.iter().enumerate() {
                    let Some(content) = msg.get("content").and_then(JsonValue::as_array) else {
                        continue;
                    };
                    for (bi, block) in content.iter().enumerate() {
                        if block.get("type").and_then(JsonValue::as_str) == Some("image")
                            && block.get("source").and_then(|s| s.get("type")).and_then(JsonValue::as_str) == Some("url")
                            && is_remote_url(block.get("source").and_then(|s| s.get("url")).and_then(JsonValue::as_str))
                        {
                            refs.push(ImageRef::Claude { msg: mi, block: bi });
                        }
                    }
                }
            }
        }
        FORMATS::GEMINI | FORMATS::GEMINI_CLI | FORMATS::VERTEX => {
            push_gemini(body.get("contents"), &mut refs);
        }
        FORMATS::ANTIGRAVITY => {
            push_gemini(body.get("request").and_then(|r| r.get("contents")), &mut refs);
        }
        _ => push_openai(body.get("messages"), &mut refs),
    }
    refs
}

/// Terapkan hasil fetch ke poin mutasi ref (persis asal):
/// openai set url string/objek; gemini delete fileData + inlineData;
/// claude source = {type:"base64", media_type, data}.
fn apply_fetched(
    body: &mut JsonValue,
    source_format: &str,
    r: ImageRef,
    fetched_url: &str,
    mime_type: &str,
) {
    let data = fetched_url.split_once(',').map(|(_, d)| d.to_string());
    match r {
        ImageRef::OpenAi { msg, block } => {
            if let Some(block_v) = body
                .get_mut("messages")
                .and_then(JsonValue::as_array_mut)
                .and_then(|m| m.get_mut(msg))
                .and_then(|m| m.get_mut("content"))
                .and_then(JsonValue::as_array_mut)
                .and_then(|c| c.get_mut(block))
            {
                if let Some(iu) = block_v.get_mut("image_url") {
                    if iu.is_string() {
                        *iu = JsonValue::String(fetched_url.to_string());
                    } else if let Some(obj) = iu.as_object_mut() {
                        obj.insert("url".to_string(), JsonValue::String(fetched_url.to_string()));
                    }
                }
            }
        }
        ImageRef::Gemini { content, part } => {
            if let Some(part_v) = gemini_contents_mut(body, source_format)
                .and_then(JsonValue::as_array_mut)
                .and_then(|c| c.get_mut(content))
                .and_then(|c| c.get_mut("parts"))
                .and_then(JsonValue::as_array_mut)
                .and_then(|p| p.get_mut(part))
            {
                if let Some(obj) = part_v.as_object_mut() {
                    obj.remove("fileData");
                    if let Some(data) = data {
                        obj.insert(
                            "inlineData".to_string(),
                            serde_json::json!({ "mimeType": mime_type, "data": data }),
                        );
                    }
                }
            }
        }
        ImageRef::Claude { msg, block } => {
            if let Some(block_v) = body
                .get_mut("messages")
                .and_then(JsonValue::as_array_mut)
                .and_then(|m| m.get_mut(msg))
                .and_then(|m| m.get_mut("content"))
                .and_then(JsonValue::as_array_mut)
                .and_then(|c| c.get_mut(block))
            {
                if let Some(obj) = block_v.as_object_mut() {
                    if let Some(data) = data {
                        obj.insert(
                            "source".to_string(),
                            serde_json::json!({ "type": "base64", "media_type": mime_type, "data": data }),
                        );
                    }
                }
            }
        }
    }
}

fn gemini_contents_mut<'a>(body: &'a mut JsonValue, source_format: &str) -> Option<&'a mut JsonValue> {
    if source_format == FORMATS::ANTIGRAVITY {
        body.get_mut("request")?.get_mut("contents")
    } else {
        body.get_mut("contents")
    }
}

/// `prefetchRemoteImages(body, sourceFormat, targetFormat, options)` —
/// Replace remote image URLs with base64 data when the target needs inline
/// data. No-op when target accepts remote URLs (e.g. openai, claude) or body
/// has none. Mengembalikan count converted. Body non-object -> 0.
pub async fn prefetch_remote_images(
    body: &mut JsonValue,
    source_format: &str,
    target_format: &str,
    options: &FetchImageOptions,
) -> usize {
    if !body.is_object() || !targets_need_base64(target_format) {
        return 0;
    }
    let refs = collect_image_refs(body, source_format);
    if refs.is_empty() {
        return 0;
    }

    let mut converted = 0usize;
    for r in refs {
        let Some(url) = r.get_url(body, source_format).map(|s| s.to_string()) else {
            continue;
        };
        if parse_data_uri(Some(&url)).is_some() {
            continue; // already inline
        }
        let Some(fetched) = fetch_image_as_base64(&url, options.clone()).await else {
            continue;
        };
        apply_fetched(body, source_format, r, &fetched.url.clone(), fetched.mime_type);
        converted += 1;
    }
    converted
}

pub fn module_name() -> &'static str {
    "open-sse/translator/concerns/prefetch.js"
}
