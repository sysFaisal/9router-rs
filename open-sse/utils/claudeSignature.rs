//! port dari 9router `open-sse/utils/claudeSignature.js` — 1:1.
//!
//! ponytail: `Buffer.from(sig, "base64")` JS bersifat lenient (mengabaikan
//! karakter invalid); jalur E/R asal juga lenient sedangkan jalur C
//! (`decodeStrictBase64`) ketat via round-trip. Di Rust: jalur E/R memakai
//! decoder lenient manual (mengabaikan karakter di luar alfabet, padding
//! opsional); jalur C memakai `base64` engine standar + round-trip persis.
//! `BigInt` varint asal dipetakan ke `u64` (nilai protobuf tag/length dalam
//! batas `buf.length` — truncation dicek seperti asal).

#![allow(dead_code)]

use std::collections::HashSet;

use base64::{engine::general_purpose::STANDARD, Engine as _};

/// `MAX_CLAUDE_SIGNATURE_LEN` asal.
pub const MAX_CLAUDE_SIGNATURE_LEN: usize = 32 * 1024 * 1024;
/// `CLAUDE_SIGNATURE_MARKER` asal.
pub const CLAUDE_SIGNATURE_MARKER: u8 = 0x12;
/// `CLAUDE_CAIS_MARKER` asal.
pub const CLAUDE_CAIS_MARKER: u8 = 0x08;
/// `CLAUDE_CAIS_MODEL_TEXT_PREFIX` asal.
pub const CLAUDE_CAIS_MODEL_TEXT_PREFIX: &str = "claude-";
/// `CLAUDE_CAQS_MIN_ENVELOPE_VERSION` asal.
pub const CLAUDE_CAQS_MIN_ENVELOPE_VERSION: u64 = 4;

/// `CLAUDE_CAQS_BLOCK_KINDS` asal (Set).
fn caws_block_kinds() -> HashSet<&'static str> {
    ["thinking", "narration"].into_iter().collect()
}

mod wire {
    pub const VARINT: u64 = 0;
    pub const FIXED64: u64 = 1;
    pub const BYTES: u64 = 2;
    pub const FIXED32: u64 = 5;
}

fn strip_cache_prefix(raw_signature: Option<&str>) -> String {
    let sig = raw_signature.unwrap_or("").trim();
    if sig.is_empty() {
        return String::new();
    }
    match sig.find('#') {
        Some(idx) => sig[idx + 1..].trim().to_string(),
        None => sig.to_string(),
    }
}

/// `hasClaudeSignaturePrefix(rawSignature)` asal.
pub fn has_claude_signature_prefix(raw_signature: Option<&str>) -> bool {
    let sig = strip_cache_prefix(raw_signature);
    !sig.is_empty() && (sig.starts_with('E') || sig.starts_with('R'))
}

fn read_varint(buf: &[u8], offset: usize) -> Result<(u64, usize), String> {
    let mut value: u64 = 0;
    let mut shift: u32 = 0;
    let mut i = offset;
    while i < buf.len() && i < offset + 10 {
        let byte = buf[i];
        value |= ((byte & 0x7f) as u64) << shift;
        if byte < 0x80 {
            return Ok((value, i + 1));
        }
        shift += 7;
        i += 1;
    }
    Err("malformed varint".to_string())
}

enum FieldValue {
    Varint(u64),
    Bytes(Vec<u8>),
    Fixed64,
    Fixed32,
}

fn walk_protobuf<F>(buf: &[u8], mut visit: F) -> Result<(), String>
where
    F: FnMut(u64, u64, &FieldValue) -> Result<(), String>,
{
    let mut offset = 0usize;
    while offset < buf.len() {
        let (tag, next) = read_varint(buf, offset)?;
        offset = next;
        let num = tag >> 3;
        let ty = tag & 7;
        if num < 1 {
            return Err("invalid field number".to_string());
        }
        if ty == wire::VARINT {
            let (v, next) = read_varint(buf, offset)?;
            offset = next;
            visit(num, ty, &FieldValue::Varint(v))?;
        } else if ty == wire::BYTES {
            let (len, start) = read_varint(buf, offset)?;
            let end = start.saturating_add(len as usize);
            if len > buf.len() as u64 || end > buf.len() {
                return Err("truncated bytes field".to_string());
            }
            let slice = buf[start..end].to_vec();
            offset = end;
            visit(num, ty, &FieldValue::Bytes(slice))?;
        } else if ty == wire::FIXED64 || ty == wire::FIXED32 {
            let size = if ty == wire::FIXED64 { 8 } else { 4 };
            if offset + size > buf.len() {
                return Err("truncated fixed field".to_string());
            }
            offset += size;
            let value = if ty == wire::FIXED64 {
                FieldValue::Fixed64
            } else {
                FieldValue::Fixed32
            };
            visit(num, ty, &value)?;
        } else {
            return Err(format!("unsupported wire type {}", ty));
        }
    }
    Ok(())
}

fn expect_type(ty: u64, want: u64, label: &str) -> Result<(), String> {
    if ty != want {
        return Err(format!("{} has wrong wire type", label));
    }
    Ok(())
}

fn decode_utf8(bytes: &[u8], label: &str) -> Result<String, String> {
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| format!("{} must be valid UTF-8", label))
}

fn is_uuid(text: &str) -> bool {
    // UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
    let parts: Vec<&str> = text.split('-').collect();
    let expected = [8usize, 4, 4, 4, 12];
    parts.len() == 5
        && parts.iter().zip(expected.iter()).all(|(part, want)| {
            part.len() == *want && part.chars().all(|c| c.is_ascii_hexdigit())
        })
}

fn inspect_claude_cais_payload(decoded: &[u8]) -> Result<(), String> {
    if decoded.is_empty() || decoded[0] != CLAUDE_CAIS_MARKER {
        return Err("missing CAIS marker".to_string());
    }

    let mut envelope_version: u64 = 0;
    let mut container: Option<Vec<u8>> = None;
    walk_protobuf(decoded, |num, ty, value| {
        if num == 1 {
            expect_type(ty, wire::VARINT, "envelope version")?;
            if let FieldValue::Varint(v) = value {
                envelope_version = *v;
            }
        } else if num == 2 {
            expect_type(ty, wire::BYTES, "container")?;
            if let FieldValue::Bytes(b) = value {
                container = Some(b.clone());
            }
        } else if num == 3 {
            expect_type(ty, wire::VARINT, "trailer")?;
        }
        Ok(())
    })?;
    let container = container.ok_or_else(|| "missing container".to_string())?;

    let mut channel_block: Option<Vec<u8>> = None;
    let mut container_signature_len = 0usize;
    walk_protobuf(&container, |num, ty, value| {
        if num == 1 {
            expect_type(ty, wire::BYTES, "channel block")?;
            if let FieldValue::Bytes(b) = value {
                channel_block = Some(b.clone());
            }
        } else if num == 5 {
            expect_type(ty, wire::BYTES, "container signature")?;
            if let FieldValue::Bytes(b) = value {
                container_signature_len = b.len();
            }
        }
        Ok(())
    })?;
    let channel_block = channel_block.ok_or_else(|| "missing channel block".to_string())?;

    let mut have_channel_id = false;
    let mut have_signature = false;
    let mut have_model_text = false;
    let mut block_kind = String::new();
    walk_protobuf(&channel_block, |num, ty, value| {
        if num == 1 {
            expect_type(ty, wire::VARINT, "channel_id")?;
            have_channel_id = true;
        } else if num == 2 || num == 3 || num == 7 {
            expect_type(ty, wire::VARINT, &format!("channel field {}", num))?;
        } else if num == 5 {
            expect_type(ty, wire::BYTES, "channel signature")?;
            if let FieldValue::Bytes(b) = value {
                if b.is_empty() {
                    return Err("empty channel signature".to_string());
                }
                have_signature = true;
            }
        } else if num == 6 {
            expect_type(ty, wire::BYTES, "model_text")?;
            if let FieldValue::Bytes(b) = value {
                let text = decode_utf8(b, "model_text")?;
                if !text.starts_with(CLAUDE_CAIS_MODEL_TEXT_PREFIX) {
                    return Err("model_text is not claude-*".to_string());
                }
                have_model_text = true;
            }
        } else if num == 8 {
            expect_type(ty, wire::BYTES, "block kind")?;
            if let FieldValue::Bytes(b) = value {
                block_kind = decode_utf8(b, "block kind")?;
            }
        } else if num == 11 {
            expect_type(ty, wire::BYTES, "context id")?;
            if let FieldValue::Bytes(b) = value {
                if !is_uuid(&decode_utf8(b, "context id")?) {
                    return Err("context id is not a UUID".to_string());
                }
            }
        }
        Ok(())
    })?;

    let is_caqs = envelope_version >= CLAUDE_CAQS_MIN_ENVELOPE_VERSION;
    if !have_signature && is_caqs && container_signature_len > 0 {
        have_signature = true;
    }
    if !have_channel_id {
        return Err("missing channel_id".to_string());
    }
    if !have_signature {
        return Err("missing signature bytes".to_string());
    }
    if !is_caqs && !have_model_text {
        return Err("missing model_text".to_string());
    }
    if is_caqs && !caws_block_kinds().contains(block_kind.as_str()) {
        return Err(format!("unexpected block kind \"{}\"", block_kind));
    }
    Ok(())
}

fn decode_strict_base64(sig: &str) -> Option<Vec<u8>> {
    let decoded = STANDARD.decode(sig).ok()?;
    if STANDARD.encode(&decoded) != sig {
        return None;
    }
    Some(decoded)
}

/// Dekode lenient ala `Buffer.from(sig, "base64")` untuk jalur E/R:
/// karakter di luar alfabet diabaikan, padding tidak wajib.
fn decode_lenient_base64(sig: &str) -> Vec<u8> {
    let filtered: String = sig
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '=' || *c == '-' || *c == '_'
        })
        .collect();
    // Normalisasi base64url -> standar + padding.
    let normalized: String = filtered
        .chars()
        .map(|c| if c == '-' { '+' } else if c == '_' { '/' } else { c })
        .collect();
    let mut padded = normalized;
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    STANDARD.decode(&padded).unwrap_or_default()
}

fn is_valid_claude_cais_signature(sig: &str) -> bool {
    let Some(decoded) = decode_strict_base64(sig) else {
        return false;
    };
    inspect_claude_cais_payload(&decoded).is_ok()
}

/// `isValidClaudeSignature(rawSignature)` asal.
pub fn is_valid_claude_signature(raw_signature: Option<&str>) -> bool {
    let sig = strip_cache_prefix(raw_signature);
    if sig.is_empty() || sig.len() > MAX_CLAUDE_SIGNATURE_LEN {
        return false;
    }
    let first = sig.as_bytes()[0];
    match first {
        b'E' => {
            let decoded = decode_lenient_base64(&sig);
            !decoded.is_empty() && decoded[0] == CLAUDE_SIGNATURE_MARKER
        }
        b'R' => {
            let outer = decode_lenient_base64(&sig);
            if outer.is_empty() || outer[0] != 0x45 {
                return false;
            }
            let inner_text = String::from_utf8_lossy(&outer).into_owned();
            let inner = decode_lenient_base64(&inner_text);
            !inner.is_empty() && inner[0] == CLAUDE_SIGNATURE_MARKER
        }
        b'C' => is_valid_claude_cais_signature(&sig),
        _ => false,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/claudeSignature.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e_form_marker_validates_and_prefix_detected() {
        // Base64 dari byte 0x12 + "abc" dimulai dengan 'E' dan decoded[0]==0x12.
        let sig = STANDARD.encode([0x12u8, b'a', b'b', b'c']);
        assert!(sig.starts_with('E'));
        assert!(is_valid_claude_signature(Some(&sig)));
        assert!(has_claude_signature_prefix(Some(&sig)));
        assert!(has_claude_signature_prefix(Some("cache#Rxyz")));
        assert!(!is_valid_claude_signature(Some("Xyz")));
        assert!(!is_valid_claude_signature(None));
    }
}
