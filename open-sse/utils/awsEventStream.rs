//! Port dari 9router `open-sse/utils/awsEventStream.js` (195 baris).
//!
//! Framing biner AWS EventStream: CRC32 dan dekode satu frame
//! (`parseEventFrame`), plus `encodeEventFrame` yang di asal hanya untuk
//! test/fixtures — ikut diport agar encode/decode tetap sejalan.
//!
//! Layout frame: `[totalLength u32][headersLength u32][preludeCrc u32]
//! [headers][payload][messageCrc u32]` (semua big-endian).
//!
//! Mapping nama: `crc32 -> crc32`, `parseEventFrame -> parse_event_frame`,
//! `encodeEventFrame -> encode_event_frame`. Error JS (`throw`) menjadi
//! `Err(String)` dengan pesan persis asal.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Header object JS (`Object.create(null)`, duplikat ditolak) menjadi
//!   [`FrameHeaders`] (vec terurut + lookup).
//! - Nilai header byte-array (type 6) JS adalah `Uint8Array`; di Rust
//!   `HeaderValue::Bytes(Vec<u8>)`.
//! - Payload JSON JS `null` untuk payload kosong/whitespace menjadi
//!   `Option<serde_json::Value>` (`None`).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::open_sse_config_aws_constants::AWS_EVENTSTREAM;

/// Tabel CRC32 (polinomial 0xEDB88320) — sama dengan asal.
fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = (value >> 1) ^ if value & 1 != 0 { 0xedb88320 } else { 0 };
        }
        *entry = value;
    }
    table
}

/// `crc32(bytes)` — CRC32 IEEE (init/final XOR 0xFFFFFFFF).
pub fn crc32(bytes: &[u8]) -> u32 {
    let table = crc32_table();
    let mut crc: u32 = 0xffffffff;
    for byte in bytes {
        crc = table[((crc ^ *byte as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}

/// Nilai satu header EventStream per byte tipe asal:
/// 0/1 bool, 2 i8, 3 i16, 4 i32, 6 byte-array, 7 string.
/// Tipe 5/8 (int64/timestamp) dan 9 (uuid) dibuang nilainya di asal —
/// keberadaan header tetap tercatat sebagai [`HeaderValue::Skipped`].
#[derive(Debug, Clone, PartialEq)]
pub enum HeaderValue {
    Bool(bool),
    Byte(i8),
    Short(i16),
    Int(i32),
    Bytes(Vec<u8>),
    Str(String),
    /// Tipe yang nilainya dilewati asal (5, 8, 9).
    Skipped,
}

/// `headers` hasil [`parse_event_frame`] (Object.create(null) asal:
/// urutan sisip dipertahankan, duplikat sudah ditolak saat parse).
#[derive(Debug, Clone, Default)]
pub struct FrameHeaders(pub Vec<(String, HeaderValue)>);

impl FrameHeaders {
    pub fn get(&self, name: &str) -> Option<&HeaderValue> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    /// `headers[name]` bila string (type 7), selain itu `None` — padan
    /// akses `event.headers[":message-type"]` dst. di executor asal.
    pub fn get_str(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(HeaderValue::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.iter().any(|(k, _)| k == name)
    }
}

/// Hasil [`parse_event_frame`]: `{ headers, payload }` asal.
#[derive(Debug, Clone)]
pub struct EventFrame {
    pub headers: FrameHeaders,
    pub payload: Option<JsonValue>,
}

/// Batas frame (`limits` param asal; default `AWS_EVENTSTREAM`).
#[derive(Debug, Clone, Copy)]
pub struct EventStreamLimits {
    pub max_message_bytes: usize,
    pub max_headers_bytes: usize,
}

impl Default for EventStreamLimits {
    fn default() -> Self {
        EventStreamLimits {
            max_message_bytes: AWS_EVENTSTREAM.max_message_bytes,
            max_headers_bytes: AWS_EVENTSTREAM.max_headers_bytes,
        }
    }
}

fn u32_be(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn i16_be(data: &[u8], offset: usize) -> i16 {
    i16::from_be_bytes([data[offset], data[offset + 1]])
}

fn i32_be(data: &[u8], offset: usize) -> i32 {
    i32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// `parseEventFrame(data, limits)` — dekode SATU frame lengkap.
/// Melempar (Err) pada kegagalan integritas apa pun daripada mengembalikan
/// data parsial, persis asal.
pub fn parse_event_frame(data: &[u8], limits: EventStreamLimits) -> Result<EventFrame, String> {
    if data.len() < 16 {
        return Err("AWS EventStream frame is shorter than 16 bytes".to_string());
    }
    let total_length = u32_be(data, 0) as usize;
    let headers_length = u32_be(data, 4) as usize;
    if total_length != data.len() {
        return Err("AWS EventStream frame length does not match its prelude".to_string());
    }
    if total_length > limits.max_message_bytes
        || headers_length > limits.max_headers_bytes
        || headers_length > total_length - 16
    {
        return Err("AWS EventStream frame bounds are invalid".to_string());
    }
    if u32_be(data, 8) != crc32(&data[..8]) {
        return Err("AWS EventStream prelude CRC mismatch".to_string());
    }
    if u32_be(data, total_length - 4) != crc32(&data[..total_length - 4]) {
        return Err("AWS EventStream message CRC mismatch".to_string());
    }

    let mut headers = FrameHeaders(Vec::new());
    let mut names: Vec<String> = Vec::new();
    let mut offset: usize = 12;
    let header_end = offset + headers_length;

    // Closure `requireBytes` asal sebagai macro lokal-emulasi via fungsi
    // inline di tiap cabang (offset berubah).
    macro_rules! require_bytes {
        ($count:expr) => {
            if offset + $count > header_end {
                return Err(
                    "AWS EventStream header exceeds its declared bounds".to_string()
                );
            }
        };
    }

    while offset < header_end {
        require_bytes!(1);
        let name_length = data[offset] as usize;
        offset += 1;
        require_bytes!(name_length + 1);
        let name = String::from_utf8_lossy(&data[offset..offset + name_length]).to_string();
        offset += name_length;
        if names.iter().any(|n| n == &name) {
            return Err(format!("AWS EventStream contains duplicate header: {name}"));
        }
        names.push(name.clone());
        let header_type = data[offset];
        offset += 1;

        let value = match header_type {
            0 | 1 => HeaderValue::Bool(header_type == 1),
            2 => {
                require_bytes!(1);
                let v = data[offset] as i8;
                offset += 1;
                HeaderValue::Byte(v)
            }
            3 => {
                require_bytes!(2);
                let v = i16_be(data, offset);
                offset += 2;
                HeaderValue::Short(v)
            }
            4 => {
                require_bytes!(4);
                let v = i32_be(data, offset);
                offset += 4;
                HeaderValue::Int(v)
            }
            5 | 8 => {
                require_bytes!(8);
                offset += 8;
                HeaderValue::Skipped
            }
            6 | 7 => {
                require_bytes!(2);
                let value_length =
                    u16::from_be_bytes([data[offset], data[offset + 1]]) as usize;
                offset += 2;
                require_bytes!(value_length);
                let bytes = data[offset..offset + value_length].to_vec();
                offset += value_length;
                if header_type == 7 {
                    HeaderValue::Str(String::from_utf8_lossy(&bytes).to_string())
                } else {
                    HeaderValue::Bytes(bytes)
                }
            }
            9 => {
                require_bytes!(16);
                offset += 16;
                HeaderValue::Skipped
            }
            other => {
                return Err(format!(
                    "AWS EventStream header {name} has unknown type {other}"
                ));
            }
        };
        headers.0.push((name, value));
    }

    let payload_bytes = &data[header_end..total_length - 4];
    if payload_bytes.is_empty() {
        return Ok(EventFrame {
            headers,
            payload: None,
        });
    }
    let payload_text = String::from_utf8_lossy(payload_bytes);
    if payload_text.trim().is_empty() {
        return Ok(EventFrame {
            headers,
            payload: None,
        });
    }
    match serde_json::from_str::<JsonValue>(&payload_text) {
        Ok(payload) => Ok(EventFrame {
            headers,
            payload: Some(payload),
        }),
        Err(error) => Err(format!(
            "AWS EventStream payload is not valid JSON ({error})"
        )),
    }
}

/// `encodeEventFrame(headers, payload)` — hanya dipakai test/fixtures di
/// asal; tidak ada di jalur request. Header string ditulis sebagai type 7.
pub fn encode_event_frame(
    headers: &[(String, String)],
    payload: Option<&JsonValue>,
) -> Vec<u8> {
    let mut header_chunks: Vec<Vec<u8>> = Vec::new();
    let mut headers_length: usize = 0;
    for (name, value) in headers {
        let name_bytes = name.as_bytes();
        let value_bytes = value.as_bytes();
        let mut chunk = Vec::with_capacity(1 + name_bytes.len() + 1 + 2 + value_bytes.len());
        chunk.push(name_bytes.len() as u8);
        chunk.extend_from_slice(name_bytes);
        chunk.push(7); // string
        chunk.extend_from_slice(&(value_bytes.len() as u16).to_be_bytes());
        chunk.extend_from_slice(value_bytes);
        headers_length += chunk.len();
        header_chunks.push(chunk);
    }

    let payload_bytes: Vec<u8> = match payload {
        None => Vec::new(),
        Some(value) => serde_json::to_string(value)
            .map(|s| s.into_bytes())
            .unwrap_or_default(),
    };
    let total_length = 16 + headers_length + payload_bytes.len();

    let mut frame = vec![0u8; total_length];
    frame[0..4].copy_from_slice(&(total_length as u32).to_be_bytes());
    frame[4..8].copy_from_slice(&(headers_length as u32).to_be_bytes());
    let prelude_crc = crc32(&frame[0..8]);
    frame[8..12].copy_from_slice(&prelude_crc.to_be_bytes());

    let mut offset = 12;
    for chunk in &header_chunks {
        frame[offset..offset + chunk.len()].copy_from_slice(chunk);
        offset += chunk.len();
    }
    frame[offset..offset + payload_bytes.len()].copy_from_slice(&payload_bytes);
    let message_crc = crc32(&frame[..total_length - 4]);
    frame[total_length - 4..].copy_from_slice(&message_crc.to_be_bytes());
    frame
}

pub fn module_name() -> &'static str {
    "open-sse/utils/awsEventStream.js"
}
