//! port dari 9router `open-sse/services/usage/grokCliQuotaFrame.js` (191 baris) —
//! decoder frame gRPC-web `GetGrokCreditsConfig` (xAI Grok CLI weekly pool).
//!
//! Mapping: `probeFrameHeader -> probe_frame_header`,
//! `decodeGrokCreditsFrame -> decode_grok_credits_frame`.
//! Bentuk hasil asal `{ percentUsed, resetAt }` dikembalikan sebagai
//! `serde_json::Value` (pola repo: mis. `shared/mimoAccount.rs`).
//!
//! Fail-open persis asal: buffer malformed apa pun -> `None`, tidak pernah panic.
//! BigInt varint asal (`MAX_VARINT_SHIFT_BITS = 70`): nilai dibaca sebagai
//! `u128` ter-shift lalu dipotong ke `f64` seperti `Number(result)` — untuk
//! timestamp detik nilai jauh di bawah batas itu.

#![allow(dead_code)]

use std::collections::HashMap;

use serde_json::json;
use serde_json::Value as JsonValue;

const FIELD_CREDITS_INFO: u64 = 1;
const CREDITS_FIELD_USAGE_RATIO: u64 = 1;
const CREDITS_FIELD_RESET_TIMESTAMP: u64 = 5;
const TIMESTAMP_FIELD_SECONDS: u64 = 1;
const TIMESTAMP_FIELD_NANOS: u64 = 2;

const WIRE_TYPE_VARINT: u64 = 0;
const WIRE_TYPE_FIXED64: u64 = 1;
const WIRE_TYPE_LENGTH_DELIMITED: u64 = 2;
const WIRE_TYPE_FIXED32: u64 = 5;

const GRPC_WEB_TRAILER_FLAG_BIT: u8 = 0x80;
const MAX_VARINT_SHIFT_BITS: u32 = 70;

/// Satu field protobuf ter-decode (padanan object `{wireType, value|bytes}` asal).
#[derive(Debug, Clone)]
enum Field {
    Varint(f64),
    Fixed64([u8; 8]),
    Fixed32([u8; 4]),
    LengthDelimited(Vec<u8>),
}

impl Field {
    fn wire_type(&self) -> u64 {
        match self {
            Field::Varint(_) => WIRE_TYPE_VARINT,
            Field::Fixed64(_) => WIRE_TYPE_FIXED64,
            Field::Fixed32(_) => WIRE_TYPE_FIXED32,
            Field::LengthDelimited(_) => WIRE_TYPE_LENGTH_DELIMITED,
        }
    }
}

/// Header frame gRPC-web ter-validasi (padanan `probeFrameHeader` asal).
#[derive(Debug, Clone, Copy)]
pub struct FrameHeader {
    pub flag: u8,
    pub payload_start: usize,
    pub payload_length: usize,
}

/// Validasi header frame pada `offset` — `None` bila buffer < 5 byte tersisa,
/// flag di luar `{0x00, 0x01, 0x80, 0x81}`, atau payload melewati akhir buffer.
pub fn probe_frame_header(buffer: &[u8], offset: usize) -> Option<FrameHeader> {
    if offset >= buffer.len() || buffer.len() - offset < 5 {
        return None;
    }
    let flag = buffer[offset];
    if !matches!(flag, 0x00 | 0x01 | 0x80 | 0x81) {
        return None;
    }
    let payload_start = offset + 5;
    let payload_length = u32::from_be_bytes([
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
        buffer[offset + 4],
    ]) as usize;
    if payload_length > buffer.len() - payload_start {
        return None;
    }
    Some(FrameHeader { flag, payload_start, payload_length })
}

/// `readVarint` asal: `(value: f64, next)` atau `None` (buffer habis / shift > 70).
fn read_varint(buffer: &[u8], offset: usize) -> Option<(f64, usize)> {
    let mut result: u128 = 0;
    let mut shift: u32 = 0;
    let mut pos = offset;
    loop {
        if pos >= buffer.len() {
            return None;
        }
        let byte = buffer[pos];
        result |= ((byte & 0x7f) as u128) << shift;
        pos += 1;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > MAX_VARINT_SHIFT_BITS {
            return None;
        }
    }
    Some((result as f64, pos))
}

fn read_length_delimited_field(buffer: &[u8], offset: usize) -> Option<(Field, usize)> {
    let (length, body_start) = read_varint(buffer, offset)?;
    if length < 0.0 || body_start as f64 + length > buffer.len() as f64 {
        return None;
    }
    let length = length as usize;
    Some((
        Field::LengthDelimited(buffer[body_start..body_start + length].to_vec()),
        body_start + length,
    ))
}

fn read_fixed_width_field<const N: usize>(buffer: &[u8], offset: usize) -> Option<([u8; N], usize)> {
    if offset + N > buffer.len() {
        return None;
    }
    let mut bytes = [0u8; N];
    bytes.copy_from_slice(&buffer[offset..offset + N]);
    Some((bytes, offset + N))
}

/// `readField` asal -> `(fieldNumber, Field, next)`.
fn read_field(buffer: &[u8], offset: usize) -> Option<(u64, Field, usize)> {
    let (tag, next) = read_varint(buffer, offset)?;
    let field_number = (tag as u64) >> 3;
    let wire_type = (tag as u64) & 0x7;
    if field_number == 0 {
        return None;
    }
    if wire_type == WIRE_TYPE_VARINT {
        let (value, next) = read_varint(buffer, next)?;
        return Some((field_number, Field::Varint(value), next));
    }
    if wire_type == WIRE_TYPE_LENGTH_DELIMITED {
        let (field, next) = read_length_delimited_field(buffer, next)?;
        return Some((field_number, field, next));
    }
    if wire_type == WIRE_TYPE_FIXED64 {
        let (bytes, next) = read_fixed_width_field::<8>(buffer, next)?;
        return Some((field_number, Field::Fixed64(bytes), next));
    }
    if wire_type == WIRE_TYPE_FIXED32 {
        let (bytes, next) = read_fixed_width_field::<4>(buffer, next)?;
        return Some((field_number, Field::Fixed32(bytes), next));
    }
    None
}

/// `decodeFields` asal: Map fieldNumber -> Field; field tak dikenal gagal total.
fn decode_fields(buffer: &[u8]) -> Option<HashMap<u64, Field>> {
    let mut fields = HashMap::new();
    let mut offset = 0;
    while offset < buffer.len() {
        let (field_number, field, next) = read_field(buffer, offset)?;
        fields.insert(field_number, field);
        offset = next;
    }
    Some(fields)
}

/// `findDataFramePayload` asal: payload frame data pertama (flag tanpa bit trailer).
fn find_data_frame_payload(buffer: &[u8]) -> Option<&[u8]> {
    let mut offset = 0;
    while offset < buffer.len() {
        let frame = probe_frame_header(buffer, offset)?;
        let frame_end = frame.payload_start + frame.payload_length;
        let is_trailer = frame.flag & GRPC_WEB_TRAILER_FLAG_BIT != 0;
        if !is_trailer {
            return Some(&buffer[frame.payload_start..frame_end]);
        }
        offset = frame_end;
    }
    None
}

fn extract_nested_message(field: Option<&Field>) -> Option<HashMap<u64, Field>> {
    match field {
        Some(Field::LengthDelimited(bytes)) => decode_fields(bytes),
        _ => None,
    }
}

/// `extractUsageRatio` asal: absen -> 0 (proto3 omission = 0% used).
fn extract_usage_ratio(field: Option<&Field>) -> Option<f64> {
    match field {
        None => Some(0.0),
        Some(Field::Fixed32(bytes)) => Some(f32::from_le_bytes(*bytes) as f64),
        Some(Field::Fixed64(bytes)) => Some(f64::from_le_bytes(*bytes)),
        Some(_) => None,
    }
}

fn extract_reset_at(field: Option<&Field>) -> Option<String> {
    let bytes = match field {
        Some(Field::LengthDelimited(bytes)) => bytes,
        _ => return None,
    };
    let timestamp_fields = decode_fields(bytes)?;
    let seconds = match timestamp_fields.get(&TIMESTAMP_FIELD_SECONDS) {
        Some(Field::Varint(v)) => *v,
        _ => 0.0,
    };
    let nanos = match timestamp_fields.get(&TIMESTAMP_FIELD_NANOS) {
        Some(Field::Varint(v)) => *v,
        _ => 0.0,
    };
    let millis = seconds * 1000.0 + (nanos / 1_000_000.0).round();
    crate::open_sse_services_usage_shared::iso_from_ms(millis)
}

/// `decodeGrokCreditsFrame(buffer)` asal -> `{percentUsed, resetAt}` JSON atau `None`.
pub fn decode_grok_credits_frame(buffer: &[u8]) -> Option<JsonValue> {
    if buffer.is_empty() {
        return None;
    }
    let framed = probe_frame_header(buffer, 0).is_some();
    let payload: &[u8] = if framed {
        find_data_frame_payload(buffer)?
    } else {
        buffer
    };
    let top_level_fields = decode_fields(payload)?;
    let credits_info = extract_nested_message(top_level_fields.get(&FIELD_CREDITS_INFO))?;
    let usage_ratio = extract_usage_ratio(credits_info.get(&CREDITS_FIELD_USAGE_RATIO))?;
    if !usage_ratio.is_finite() || usage_ratio < 0.0 {
        return None;
    }
    Some(json!({
        "percentUsed": (usage_ratio * 100.0).min(100.0),
        "resetAt": extract_reset_at(credits_info.get(&CREDITS_FIELD_RESET_TIMESTAMP)),
    }))
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/grokCliQuotaFrame.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    // Protobuf helpers for fixtures (varint tag/value encoding).
    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
        out
    }
    fn ld_field(num: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = varint((num << 3) | 2);
        out.extend(varint(payload.len() as u64));
        out.extend(payload);
        out
    }
    fn f32_field(num: u64, value: f32) -> Vec<u8> {
        let mut out = varint((num << 3) | 5);
        out.extend(value.to_le_bytes());
        out
    }
    fn varint_field(num: u64, value: u64) -> Vec<u8> {
        let mut out = varint((num << 3) | 0);
        out.extend(varint(value));
        out
    }
    fn timestamp_field(seconds: u64, nanos: u64) -> Vec<u8> {
        let mut ts = varint_field(1, seconds);
        if nanos > 0 {
            ts.extend(varint_field(2, nanos));
        }
        ld_field(5, &ts)
    }
    fn grpc_frame(payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8];
        out.extend((payload.len() as u32).to_be_bytes());
        out.extend(payload);
        out
    }

    #[test]
    fn decode_framed_and_raw() {
        // credits info: field1 fixed32 ratio 0.35, field5 timestamp 1700000000s + 500ms nanos
        let mut credits = f32_field(1, 0.35);
        credits.extend(timestamp_field(1_700_000_000, 500_000_000));
        let payload = ld_field(1, &credits);

        let decoded = decode_grok_credits_frame(&grpc_frame(&payload)).expect("framed");
        // f32 0.35 -> 34.9999994% (JS readFloatLE sama); toleransi 1e-9 mustahil.
        assert!((decoded["percentUsed"].as_f64().unwrap() - 35.0).abs() < 1e-4);
        assert_eq!(decoded["resetAt"], json!("2023-11-14T22:13:20.500Z"));

        let decoded = decode_grok_credits_frame(&payload).expect("raw");
        assert!((decoded["percentUsed"].as_f64().unwrap() - 35.0).abs() < 1e-4);
    }

    #[test]
    fn probe_header_validation() {
        assert!(probe_frame_header(&[], 0).is_none());
        assert!(probe_frame_header(&[0, 0, 0], 0).is_none());
        assert!(probe_frame_header(&[0x02, 0, 0, 0, 0], 0).is_none());
        assert!(probe_frame_header(&[0x00, 0, 0, 0, 5], 0).is_none());
        let h = probe_frame_header(&[0x80, 0, 0, 0, 2, 9, 9], 0).unwrap();
        assert_eq!(h.flag, 0x80);
        assert_eq!(h.payload_length, 2);
    }

    #[test]
    fn trailer_only_and_malformed_return_none() {
        // frame trailer saja -> tidak ada payload data
        let trailer = grpc_frame(&[]);
        let mut trailer_only = trailer.clone();
        trailer_only[0] = 0x80;
        assert!(decode_grok_credits_frame(&trailer_only).is_none());
        // garbage
        assert!(decode_grok_credits_frame(&[0xff, 0xff, 0xff]).is_none());
        assert!(decode_grok_credits_frame(&[]).is_none());
        // field ratio bukan fixed32/64 -> None (asal: extractUsageRatio null)
        let payload = ld_field(1, &varint_field(1, 42));
        assert!(decode_grok_credits_frame(&payload).is_none());
        // ratio absen -> 0 (proto3 omission)
        let payload = ld_field(1, &timestamp_field(1_700_000_000, 0));
        let decoded = decode_grok_credits_frame(&payload).unwrap();
        assert_eq!(decoded["percentUsed"], json!(0.0));
        assert_eq!(decoded["resetAt"], json!("2023-11-14T22:13:20.000Z"));
        // ratio > 1 -> clamp 100 (asal min(100, r*100))
        let payload = ld_field(1, &f32_field(1, 1.5));
        assert_eq!(decode_grok_credits_frame(&payload).unwrap()["percentUsed"], json!(100.0));
    }

    #[test]
    fn data_frame_after_trailer() {
        // trailer frame dulu, lalu data frame
        let mut buf = vec![0x80u8];
        buf.extend(0u32.to_be_bytes());
        let mut credits = f32_field(1, 0.1);
        credits.extend(timestamp_field(1_700_000_000, 0));
        let payload = ld_field(1, &credits);
        buf.extend(grpc_frame(&payload));
        let decoded = decode_grok_credits_frame(&buf).unwrap();
        assert!((decoded["percentUsed"].as_f64().unwrap() - 10.0).abs() < 1e-4);
    }
}
