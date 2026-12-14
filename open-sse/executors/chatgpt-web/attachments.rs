//! Port dari 9router `open-sse/executors/chatgpt-web/attachments.js` (242 baris).
//!
//! Ekstraksi + resolusi attachment data-URL saja. `Buffer.from(.., "base64")`
//! diganti crate `base64` yang sudah ada; validasi byte-exact mengikuti asal
//! (re-encode tanpa padding dibandingkan).

#![allow(dead_code)]

use base64::Engine;
use serde_json::Value as JsonValue;

use super::imageSniff::{sniff_image_dimensions, sniff_image_format};

/// `MAX_CHATGPT_WEB_ATTACHMENTS` asal.
pub const MAX_CHATGPT_WEB_ATTACHMENTS: usize = 10;
/// `MAX_CHATGPT_WEB_IMAGE_BYTES` asal.
pub const MAX_CHATGPT_WEB_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// `MAX_CHATGPT_WEB_FILE_BYTES` asal.
pub const MAX_CHATGPT_WEB_FILE_BYTES: usize = 50 * 1024 * 1024;
/// `MAX_CHATGPT_WEB_TOTAL_ATTACHMENT_BYTES` asal.
pub const MAX_CHATGPT_WEB_TOTAL_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024;

const MAX_FILENAME_CHARS: usize = 180;

/// `ChatGptWebAttachmentError` asal (status 400).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatGptWebAttachmentError {
    pub message: String,
    pub status: u16,
}

impl ChatGptWebAttachmentError {
    pub fn new(message: impl Into<String>) -> Self {
        ChatGptWebAttachmentError {
            message: message.into(),
            status: 400,
        }
    }
}

impl std::fmt::Display for ChatGptWebAttachmentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ChatGptWebAttachmentError {}

fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

fn optional_string(value: Option<&JsonValue>) -> Option<String> {
    match value {
        Some(JsonValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

fn sanitize_filename(value: Option<String>, fallback: &str) -> String {
    let leaf = value
        .unwrap_or_default()
        .split(['\\', '/'])
        .last()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let safe = if leaf.is_empty() { fallback.to_string() } else { leaf };
    safe.chars().take(MAX_FILENAME_CHARS).collect()
}

fn mime_from_data_url(reference: &str) -> Option<String> {
    // /^data:([^;,]+);base64,/i
    if reference.len() < 5 || !reference[..5].eq_ignore_ascii_case("data:") {
        return None;
    }
    let rest = &reference[5..];
    let semi = rest.find(';')?;
    let mime = rest[..semi].trim();
    if mime.is_empty() {
        return None;
    }
    let after = &rest[semi + 1..];
    if after.len() >= 7 && after[..6].eq_ignore_ascii_case("base64") && after.chars().nth(6) == Some(',') {
        Some(mime.to_lowercase())
    } else {
        None
    }
}

fn image_extension_for(mime: Option<&str>, reference: &str) -> &'static str {
    let mapped = match mime {
        Some("image/gif") => Some("gif"),
        Some("image/jpeg") | Some("image/jpg") => Some("jpg"),
        Some("image/png") => Some("png"),
        Some("image/webp") => Some("webp"),
        _ => None,
    };
    if let Some(ext) = mapped {
        return ext;
    }
    // /\.([a-zA-Z0-9]{2,5})$/ pada pathname URL.
    let pathname = reference
        .splitn(2, "://")
        .nth(1)
        .and_then(|r| r.find('/').map(|i| &r[i..]))
        .unwrap_or(reference)
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    if let Some(dot) = pathname.rfind('.') {
        let ext = &pathname[dot + 1..];
        if (2..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            let lower = ext.to_lowercase();
            return match lower.as_str() {
                "gif" => "gif",
                "jpeg" | "jpg" => "jpg",
                "png" => "png",
                "webp" => "webp",
                _ => "png",
            };
        }
    }
    "png"
}

/// Sumber attachment asal (`{kind, ref, name, mimeType?, messageIndex?, partIndex?}`).
#[derive(Debug, Clone, PartialEq)]
pub enum AttachmentSource {
    Image {
        reference: String,
        name: String,
        mime_type: Option<String>,
        message_index: usize,
        part_index: usize,
    },
    File {
        reference: String,
        name: String,
        mime_type: Option<String>,
    },
}

impl AttachmentSource {
    pub fn kind(&self) -> &'static str {
        match self {
            AttachmentSource::Image { .. } => "image",
            AttachmentSource::File { .. } => "file",
        }
    }
    pub fn reference(&self) -> &str {
        match self {
            AttachmentSource::Image { reference, .. } => reference,
            AttachmentSource::File { reference, .. } => reference,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            AttachmentSource::Image { name, .. } => name,
            AttachmentSource::File { name, .. } => name,
        }
    }
    pub fn mime_type(&self) -> Option<&str> {
        match self {
            AttachmentSource::Image { mime_type, .. } => mime_type.as_deref(),
            AttachmentSource::File { mime_type, .. } => mime_type.as_deref(),
        }
    }
}

fn file_payload(part: &JsonValue) -> &JsonValue {
    match part.get("file") {
        Some(f) if is_record(f) => f,
        _ => part,
    }
}

fn file_source_from_part(part: &JsonValue) -> Result<AttachmentSource, ChatGptWebAttachmentError> {
    let file = file_payload(part);
    let file_data = optional_string(file.get("file_data").or_else(|| part.get("file_data")));
    let mime_type = optional_string(file.get("mime_type").or_else(|| part.get("mime_type")))
        .map(|s| s.to_lowercase());
    let Some(mut reference) = file_data else {
        return Err(ChatGptWebAttachmentError::new(
            "ChatGPT Web file input requires base64 file_data",
        ));
    };
    if !reference.to_lowercase().starts_with("data:") {
        reference = format!(
            "data:{};base64,{}",
            mime_type.as_deref().unwrap_or("application/octet-stream"),
            reference
        );
    }
    Ok(AttachmentSource::File {
        reference,
        name: sanitize_filename(
            optional_string(file.get("filename").or_else(|| part.get("filename"))),
            "attachment.bin",
        ),
        mime_type,
    })
}

/// `isChatGptWebAttachmentContentPart(value)` asal.
pub fn is_chat_gpt_web_attachment_content_part(value: &JsonValue) -> bool {
    if let JsonValue::String(s) = value {
        return s.to_lowercase().starts_with("data:image/");
    }
    if !is_record(value) {
        return false;
    }
    let type_lower = optional_string(value.get("type")).map(|s| s.to_lowercase());
    matches!(
        type_lower.as_deref(),
        Some("file" | "image" | "image_url" | "input_file" | "input_image")
    )
}

fn extract_image_sources(messages: &[JsonValue]) -> Vec<AttachmentSource> {
    let mut sources = Vec::new();
    for (message_index, message) in messages.iter().enumerate() {
        let Some(content) = message.get("content").and_then(JsonValue::as_array) else {
            continue;
        };
        for (part_index, part) in content.iter().enumerate() {
            if !is_record(part) {
                continue;
            }
            let type_lower = optional_string(part.get("type")).map(|s| s.to_lowercase());
            let reference: Option<String> = match type_lower.as_deref() {
                Some("image_url") => {
                    let url_obj = part.get("image_url");
                    optional_string(url_obj.and_then(|u| u.get("url")))
                }
                Some("input_image") => optional_string(
                    part.get("image_url").or_else(|| part.get("url")),
                ),
                Some("image") => match part.get("source") {
                    Some(JsonValue::String(_)) => optional_string(part.get("source")),
                    _ => None,
                },
                _ => None,
            };
            let Some(reference) = reference else { continue };
            let explicit_name = optional_string(part.get("filename").or_else(|| part.get("name")));
            let index = sources.len() + 1;
            let mime_type = mime_from_data_url(&reference);
            let name = sanitize_filename(
                explicit_name,
                &format!("image-{}.{}", index, image_extension_for(mime_type.as_deref(), &reference)),
            );
            sources.push(AttachmentSource::Image {
                reference,
                name,
                mime_type,
                message_index,
                part_index,
            });
        }
    }
    sources
}

fn extract_file_sources(messages: &[JsonValue]) -> Result<Vec<AttachmentSource>, ChatGptWebAttachmentError> {
    let mut sources = Vec::new();
    for message in messages {
        let Some(content) = message.get("content").and_then(JsonValue::as_array) else {
            continue;
        };
        for part in content {
            if !is_record(part) {
                continue;
            }
            let type_lower = optional_string(part.get("type")).map(|s| s.to_lowercase());
            if matches!(type_lower.as_deref(), Some("file" | "input_file")) {
                sources.push(file_source_from_part(part)?);
            }
        }
    }
    Ok(sources)
}

/// `extractChatGptWebAttachmentSources(messages)` asal.
pub fn extract_chat_gpt_web_attachment_sources(
    messages: &[JsonValue],
) -> Result<Vec<AttachmentSource>, ChatGptWebAttachmentError> {
    let mut sources = extract_image_sources(messages);
    sources.extend(extract_file_sources(messages)?);
    if sources.len() > MAX_CHATGPT_WEB_ATTACHMENTS {
        return Err(ChatGptWebAttachmentError::new(format!(
            "ChatGPT Web accepts at most {} attachments per request",
            MAX_CHATGPT_WEB_ATTACHMENTS
        )));
    }
    Ok(sources)
}

fn decode_data_url(reference: &str) -> Result<(Vec<u8>, String), ChatGptWebAttachmentError> {
    let comma = reference.find(',').ok_or_else(|| {
        ChatGptWebAttachmentError::new("Attachment data URL is malformed")
    })?;
    let header = &reference[5..comma];
    let header_lower = header.to_lowercase();
    let has_base64 = header_lower == "base64"
        || header_lower.starts_with("base64;")
        || header_lower.starts_with(";base64");
    if !has_base64 {
        return Err(ChatGptWebAttachmentError::new(
            "Attachment data URL must be base64 encoded",
        ));
    }
    let mime_type = header
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let mime_type = if mime_type.is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime_type
    };
    let raw = &reference[comma + 1..];
    if raw.len() > MAX_CHATGPT_WEB_FILE_BYTES * 2 {
        return Err(ChatGptWebAttachmentError::new("Attachment is too large"));
    }
    let normalized: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let padding = normalized.chars().rev().take_while(|c| *c == '=').count();
    let alphabet_ok = normalized
        .chars()
        .take(normalized.len().saturating_sub(padding))
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/');
    if normalized.is_empty() || normalized.len() % 4 != 0 || padding > 2 || !alphabet_ok {
        return Err(ChatGptWebAttachmentError::new(
            "Attachment contains invalid base64 data",
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&normalized)
        .map_err(|_| {
            ChatGptWebAttachmentError::new("Attachment contains invalid base64 data")
        })?;
    let reencoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    if bytes.is_empty()
        || reencoded.trim_end_matches('=') != normalized.trim_end_matches('=')
    {
        return Err(ChatGptWebAttachmentError::new(
            "Attachment contains invalid base64 data",
        ));
    }
    Ok((bytes, mime_type))
}

fn validate_image(
    bytes: &[u8],
    declared_mime: &str,
) -> Result<(String, u32, u32), ChatGptWebAttachmentError> {
    let format = sniff_image_format(bytes);
    let dimensions = sniff_image_dimensions(bytes);
    let detected = match format {
        Some("jpeg") => Some("image/jpeg"),
        Some(f) => Some(match f {
            "png" => "image/png",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "image/png",
        }),
        None => None,
    };
    let (Some(detected), Some(dims)) = (detected, dimensions) else {
        return Err(ChatGptWebAttachmentError::new(
            "Image attachment is undecodable or unsupported",
        ));
    };
    if declared_mime.starts_with("image/") && declared_mime != detected {
        let jpeg_alias = declared_mime == "image/jpg" && detected == "image/jpeg";
        if !jpeg_alias {
            return Err(ChatGptWebAttachmentError::new(
                "Image attachment type does not match its data",
            ));
        }
    }
    if dims.width.max(dims.height) > super::imageSniff::MAX_IMAGE_DECODE_EDGE
        || dims.width as u64 * dims.height as u64 > super::imageSniff::MAX_IMAGE_PIXELS
    {
        return Err(ChatGptWebAttachmentError::new(
            "Image attachment dimensions are too large",
        ));
    }
    Ok((detected.to_string(), dims.width, dims.height))
}

/// Hasil `resolveChatGptWebAttachments` asal.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedAttachment {
    Image {
        name: String,
        mime_type: String,
        size: usize,
        data: Vec<u8>,
        width: u32,
        height: u32,
    },
    File {
        name: String,
        mime_type: String,
        size: usize,
        data: Vec<u8>,
    },
}

/// `resolveChatGptWebAttachments(sources)` asal — hanya data URL.
pub fn resolve_chat_gpt_web_attachments(
    sources: &[AttachmentSource],
) -> Result<Vec<ResolvedAttachment>, ChatGptWebAttachmentError> {
    if sources.len() > MAX_CHATGPT_WEB_ATTACHMENTS {
        return Err(ChatGptWebAttachmentError::new(format!(
            "ChatGPT Web accepts at most {} attachments per request",
            MAX_CHATGPT_WEB_ATTACHMENTS
        )));
    }
    let mut resolved = Vec::new();
    let mut total = 0usize;
    for source in sources {
        let cap = if source.kind() == "image" {
            MAX_CHATGPT_WEB_IMAGE_BYTES
        } else {
            MAX_CHATGPT_WEB_FILE_BYTES
        };
        if !source.reference().to_lowercase().starts_with("data:") {
            return Err(ChatGptWebAttachmentError::new(
                "ChatGPT Web attachments must be data URLs",
            ));
        }
        let (bytes, loaded_mime) = decode_data_url(source.reference())?;
        if bytes.is_empty() {
            return Err(ChatGptWebAttachmentError::new("Attachment is empty"));
        }
        if bytes.len() > cap {
            return Err(ChatGptWebAttachmentError::new("Attachment is too large"));
        }
        total += bytes.len();
        if total > MAX_CHATGPT_WEB_TOTAL_ATTACHMENT_BYTES {
            return Err(ChatGptWebAttachmentError::new(
                "Combined ChatGPT Web attachments are too large",
            ));
        }
        match source {
            AttachmentSource::Image { .. } => {
                let declared = source.mime_type().map(str::to_string).unwrap_or_else(|| loaded_mime.clone());
                let (mime_type, width, height) = validate_image(&bytes, &declared)?;
                resolved.push(ResolvedAttachment::Image {
                    name: source.name().to_string(),
                    mime_type,
                    size: bytes.len(),
                    data: bytes,
                    width,
                    height,
                });
            }
            AttachmentSource::File { .. } => {
                resolved.push(ResolvedAttachment::File {
                    name: source.name().to_string(),
                    mime_type: source.mime_type().unwrap_or(&loaded_mime).to_string(),
                    size: bytes.len(),
                    data: bytes,
                });
            }
        }
    }
    Ok(resolved)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/attachments.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extract_image_part() {
        let messages = vec![json!({
            "role": "user",
            "content": [
                {"type": "text", "text": "hi"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
            ]
        })];
        let sources = extract_chat_gpt_web_attachment_sources(&messages).unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].kind(), "image");
        assert_eq!(sources[0].name(), "image-1.png");
    }

    #[test]
    fn reject_remote_ref() {
        let sources = vec![AttachmentSource::Image {
            reference: "https://example.com/a.png".into(),
            name: "a.png".into(),
            mime_type: None,
            message_index: 0,
            part_index: 0,
        }];
        let err = resolve_chat_gpt_web_attachments(&sources).unwrap_err();
        assert!(err.message.contains("must be data URLs"), "{}", err.message);
        assert_eq!(err.status, 400);
    }
}
