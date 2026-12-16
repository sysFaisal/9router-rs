//! Port dari 9router `open-sse/executors/codebuddy-cn.js` (112 baris).
//!
//! `CodeBuddyExecutor extends DefaultExecutor("codebuddy-cn")`:
//! - `execute`: response sukses + `content-type` event-stream ->
//!   [`normalize_codebuddy_stream`] dan hapus `content-length`/
//!   `content-encoding`.
//! - `transformRequest`: `stream = true` SELALU sesudah super; system
//!   prompt agen (panjang >2000 ATAU regex AGENT_PATTERN asal) diganti
//!   `NEUTRAL_PROMPT`, bentuk string/array content dipertahankan;
//!   `reasoning_effort` none/off dihapus, nilai lain -> `reasoning_summary:
//!   "auto"`.
//! - `parseError`: code 6004 / pesan frequency-limit -> 429 + `resetsAtMs`
//!   dari tanggal yang disebut pesan (regex asal diparse manual; tidak ada
//!   crate regex di Cargo.toml).
//!
//! Nama fungsi mengikuti mapping JS: `transformRequest -> transform_request`,
//! `parseError -> parse_error`, `normalizeCodeBuddyStream ->
//! normalize_codebuddy_stream` (di `utils/codebuddyStream.rs`).
//!
//! ponytail: `utils/codebuddyStream.rs` belum terdaftar di crate-root;
//! deklarasi lokal di file ini (lihat blok `pub mod codebuddy_stream`).
//! Upgrade path: koordinator hoist deklarasi ke `src/main.rs`, lalu ganti
//! path lokal di sini menjadi `crate::...`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use super::base::BaseExecutor;
use super::default_executor::DefaultExecutor;

// codebuddyStream terdaftar sekali di crate root (`open_sse_utils_codebuddy_stream`).
pub use crate::open_sse_utils_codebuddy_stream::normalize_codebuddy_stream;

/// `NEUTRAL_PROMPT` (codebuddy-cn.js / codebuddy-intl.js asal).
pub const NEUTRAL_PROMPT: &str =
    "You are a helpful AI assistant that helps with software engineering tasks.";

/// `msg` pada `parseError` asal: `data?.msg || data?.message ||
/// data?.error?.message || ""` (truthiness JS: null/undefined/false/0/"" lewat).
fn js_truthy_str(value: Option<&JsonValue>) -> Option<&str> {
    match value {
        Some(JsonValue::String(s)) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    }
}

/// `data?.msg || data?.message || data?.error?.message || ""`.
fn error_msg(data: &JsonValue) -> &str {
    js_truthy_str(data.get("msg"))
        .or_else(|| js_truthy_str(data.get("message")))
        .or_else(|| js_truthy_str(data.get("error").and_then(|e| e.get("message"))))
        .unwrap_or("")
}

/// Batas "panjang" JS: `text.length` adalah jumlah unit UTF-16.
fn js_len_utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Flatten content asal:
/// `typeof content === "string" ? content : Array.isArray(content) ?
/// content.map(b => b && typeof b.text === "string" ? b.text : "").join("\n") : ""`.
pub fn flatten_content(content: Option<&JsonValue>) -> String {
    match content {
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(blocks)) => blocks
            .iter()
            .map(|b| b.get("text").and_then(JsonValue::as_str).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `AGENT_PATTERN.test(text)` asal — regex JS case-insensitive berikut,
/// diparse manual (Cargo.toml tanpa crate regex):
///
/// `/you are claude code|claude.?code.+official.+cli|anthropic.+official.+cli|anxthxropic.+official.+cli|you are (?:cursor|windsurf|cline|aider|continue|copilot|cody)|you are an? (?:ai )?(?:coding |code )?agent|cc_entrypoint\s*=\s*(?:cli|vscode|jetbrains|gui)|claude.?code.+issues|give feedback.+claude.?code|you are .{0,30}(?:powerful )?ai agent|orchestration capabilities|OhMyOpenCode|<agent-identity>|<Role>|<Behavior_Instructions>/i`
///
/// `.` tidak melintasi `\n` dan `.+` butuh >=1 char sebaris yang sama.
/// String di-lowercase sekali (JS flag `i`: Unicode case folding bersifat
/// per-char; untuk pola ASCII ini lowercase teks cukup, sama seperti pola
/// QUOTA_WORDS di minimax-code.rs).
pub fn agent_pattern_test(text: &str) -> bool {
    let lower = text.to_lowercase();
    // Alternatif literal persis.
    const LITERALS: &[&str] = &[
        "you are claude code",
        "orchestration capabilities",
        "ohmyopencode",
        "<agent-identity>",
        "<role>",
        "<behavior_instructions>",
    ];
    if LITERALS.iter().any(|lit| lower.contains(lit)) {
        return true;
    }
    // Alternatif berurutan pada baris yang sama (`.` asal tidak melintasi \n).
    for line in lower.split('\n') {
        if line_has_agent_pattern(line) {
            return true;
        }
    }
    false
}

/// Posisi akhir `claude.?code` mulai di `base` (sesudah "claude"):
/// kandidat hanya bila "code" benar-benar ada di sana (0 atau 1 char antara).
fn claude_code_ends(line: &str, base: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    if line[base..].starts_with("code") {
        ends.push(base + "code".len());
    }
    if line.len() > base && line[base..].chars().next().is_some() {
        let next = line[base..].char_indices().nth(1).map(|(off, _)| base + off);
        if let Some(next) = next {
            if line[next..].starts_with("code") {
                ends.push(next + "code".len());
            }
        }
    }
    ends
}

/// Satu baris regex tanpa `\n`, pola `A . B` (`.+` = >=1 char antara).
fn gap_pos(line: &str, from: usize, a: &str, b: &str) -> Option<usize> {
    let start = match line[from..].find(a) {
        Some(i) => from + i + a.len(),
        None => return None,
    };
    match line[start..].find(b) {
        Some(j) if j >= 1 => Some(start + j + b.len()),
        _ => None,
    }
}

/// `you are (?:cursor|windsurf|cline|aider|continue|copilot|cody)` dan
/// `you are .{0,30}(?:powerful )?ai agent`.
fn line_you_are(line: &str) -> bool {
    const BRANDS: &[&str] = &[
        "cursor",
        "windsurf",
        "cline",
        "aider",
        "continue",
        "copilot",
        "cody",
    ];
    let mut from = 0;
    while let Some(i) = line[from..].find("you are ") {
        let rest = &line[from + i + 8..];
        if BRANDS.iter().any(|b| rest.starts_with(b)) {
            return true;
        }
        from += i + 1;
    }
    // `you are .{0,30}` lalu `(?:powerful )?ai agent`.
    let mut from = 0;
    while let Some(i) = line[from..].find("you are ") {
        let rest = &line[from + i + 8..];
        let rest_chars: Vec<char> = rest.chars().collect();
        let max = rest_chars.len().min(30);
        for n in 0..=max {
            let tail: String = rest_chars[n..].iter().collect();
            if tail.starts_with("ai agent") || tail.starts_with("powerful ai agent") {
                return true;
            }
        }
        from += i + 1;
    }
    false
}

/// `you are an? (?:ai )?(?:coding |code )?agent`.
fn line_you_are_agent(line: &str) -> bool {
    let Some(i) = line.find("you are ") else { return false };
    let mut rest = &line[i + 8..];
    // `an?` (= "a" atau "an")
    if rest.starts_with("an ") {
        rest = &rest[3..];
    } else if rest.starts_with("a ") {
        rest = &rest[2..];
    } else {
        return false;
    }
    // `(?:ai )?`
    if let Some(r) = rest.strip_prefix("ai ") {
        rest = r;
    }
    // `(?:coding |code )?`
    if let Some(r) = rest.strip_prefix("coding ") {
        rest = r;
    } else if let Some(r) = rest.strip_prefix("code ") {
        rest = r;
    }
    rest.starts_with("agent")
}

/// `cc_entrypoint\s*=\s*(?:cli|vscode|jetbrains|gui)`.
fn line_cc_entrypoint(line: &str) -> bool {
    const VALUES: &[&str] = &["cli", "vscode", "jetbrains", "gui"];
    let Some(i) = line.find("cc_entrypoint") else { return false };
    let rest = &line[i + "cc_entrypoint".len()..];
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace());
    let Some(rest) = rest.strip_prefix('=') else { return false };
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace());
    VALUES.iter().any(|v| rest.starts_with(v))
}

/// `claude.?code.+X` dan `anthropic.+official.+cli` pada satu baris.
fn line_claude_gaps(line: &str) -> bool {
    // `claude.?code.+official.+cli`
    {
        let mut from = 0;
        while let Some(i) = line[from..].find("claude") {
            let base = from + i + "claude".len();
            for end in claude_code_ends(line, base) {
                if gap_pos(line, end, "official", "cli").is_some() {
                    return true;
                }
            }
            from = base;
        }
    }
    // `claude.?code.+issues`: >=1 char antara akhir "code" dan "issues".
    {
        let mut from = 0;
        while let Some(i) = line[from..].find("claude") {
            let base = from + i + "claude".len();
            for end in claude_code_ends(line, base) {
                if let Some(j) = line[end..].find("issues") {
                    // `.+` butuh >=1 karakter (bukan byte) sebelum "issues";
                    // untuk teks UTF-8, j >= 1 byte selalu berarti >=1 char
                    // kecuali bila byte itu separuh surrogate — tidak relevan
                    // untuk pola ASCII ini.
                    if j >= 1 {
                        return true;
                    }
                }
            }
            from = base;
        }
    }
    // `anthropic.+official.+cli` / `anxthxropic.+official.+cli`
    for word in ["anthropic", "anxthxropic"] {
        let mut from = 0;
        while let Some(i) = line[from..].find(word) {
            let end = from + i + word.len();
            if gap_pos(line, end, "official", "cli").is_some() {
                return true;
            }
            from = end;
        }
    }
    false
}

/// `give feedback.+claude.?code` pada satu baris.
fn line_give_feedback(line: &str) -> bool {
    let Some(i) = line.find("give feedback") else { return false };
    let from = i + "give feedback".len();
    // `.+` antara "give feedback" dan "claude": >=1 char (. satu karakter,
    // bukan byte: batasnya posisi char pertama setelah "give feedback").
    let min_claude_start = line[from..]
        .char_indices()
        .nth(1)
        .map(|(off, _)| from + off)
        .unwrap_or(usize::MAX);
    let mut search = from;
    while let Some(j) = line[search..].find("claude") {
        let claude_start = search + j;
        let claude_end = claude_start + "claude".len();
        if claude_start >= min_claude_start
            && (line[claude_end..].starts_with("code")
                || line[claude_end + 1..].starts_with("code"))
        {
            return true;
        }
        search = claude_end;
    }
    false
}

fn line_has_agent_pattern(line: &str) -> bool {
    line_you_are(line)
        || line_you_are_agent(line)
        || line_cc_entrypoint(line)
        || line_claude_gaps(line)
        || line_give_feedback(line)
}

/// Regex tanggal `parseError` asal:
/// `/(\d{4}-\d{2}-\d{2})\s+(\d{2}:\d{2}:\d{2})(?:\s*UTC\+?([0-9:]+))?/i`
/// — tanpa crate regex, parse manual. Mengembalikan epoch ms seperti
/// `new Date("YYYY-MM-DDThh:mm:ss+HH:MM").getTime()` untuk tanggal valid.
fn parse_reset_timestamp_ms(msg: &str) -> Option<i64> {
    let bytes = msg.as_bytes();
    let mut i = 0;
    while i + 19 <= bytes.len() {
        if let Some((ms, _)) = try_parse_timestamp(&bytes[i..]) {
            return Some(ms);
        }
        i += 1;
    }
    None
}

fn digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    if start + len > bytes.len() {
        return None;
    }
    let mut value: u32 = 0;
    for &b in &bytes[start..start + len] {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value * 10 + u32::from(b - b'0');
    }
    Some(value)
}

/// Coba parse pola tanggal di posisi 0 slice; kembalikan (epochMs, byteLen).
fn try_parse_timestamp(s: &[u8]) -> Option<(i64, usize)> {
    let year = digits(s, 0, 4)?;
    if s.get(4) != Some(&b'-') {
        return None;
    }
    let month = digits(s, 5, 2)?;
    if s.get(7) != Some(&b'-') {
        return None;
    }
    let day = digits(s, 8, 2)?;
    // `\s+` separator (JS \s Unicode; pesan upstream ASCII).
    let mut idx = 10;
    let ws_start = idx;
    while idx < s.len() && matches!(s[idx], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        idx += 1;
    }
    if idx == ws_start {
        return None;
    }
    let hour = digits(s, idx, 2)?;
    if s.get(idx + 2) != Some(&b':') {
        return None;
    }
    let minute = digits(s, idx + 3, 2)?;
    if s.get(idx + 5) != Some(&b':') {
        return None;
    }
    let second = digits(s, idx + 6, 2)?;
    idx += 8;
    // `(?:\s*UTC\+?([0-9:]+))?` — capture group 3 opsional.
    let mut tz = "+08:00".to_string();
    let mut j = idx;
    while j < s.len() && matches!(s[j], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        j += 1;
    }
    if s[j..].len() >= 3 && s[j..j + 3].eq_ignore_ascii_case(b"UTC") {
        let mut k = j + 3;
        let mut signed = false;
        if s.get(k) == Some(&b'+') {
            signed = true;
            k += 1;
        }
        let digits_start = k;
        while k < s.len() && (s[k].is_ascii_digit() || s[k] == b':') {
            k += 1;
        }
        let raw = std::str::from_utf8(&s[digits_start..k]).ok()?;
        if !raw.is_empty() {
            // pola asal: match[3].includes(":") ? (startsWith("+") ? match[3] : `+${match[3]}`)
            //            : `+${match[3].padStart(2, "0")}:00`
            // match[3] sendiri tidak menyertakan '+' (di luar capture), jadi:
            tz = if raw.contains(':') {
                format!("+{raw}")
            } else {
                // JS: `+${match[3].padStart(2, "0")}:00`
                let padded = if raw.len() < 2 {
                    format!("0{raw}")
                } else {
                    raw.to_string()
                };
                format!("+{padded}:00")
            };
            let _ = signed;
            idx = k;
        }
    }
    let offset = parse_tz_offset(&tz)?;
    let naive = chrono::NaiveDate::from_ymd_opt(year as i32, month, day)?
        .and_hms_opt(hour, minute, second)?;
    let local_ms = naive.and_utc().timestamp_millis();
    Some((local_ms - offset, idx))
}

/// Offset `±HH:MM` -> milidetik (UTC+08:00 = 8*3600*1000). Tanggal invalid
/// (bulan 13, 30 Feb, jam 25) -> None seperti `isNaN(dt.getTime())` asal.
fn parse_tz_offset(tz: &str) -> Option<i64> {
    let (sign, rest) = match tz.strip_prefix('+') {
        Some(r) => (1i64, r),
        None => match tz.strip_prefix('-') {
            Some(r) => (-1i64, r),
            None => return None,
        },
    };
    let (hh, mm) = rest.split_once(':')?;
    let h: i64 = hh.parse().ok()?;
    let m: i64 = mm.parse().ok()?;
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) {
        return None;
    }
    Some(sign * (h * 3600 + m * 60) * 1000)
}

/// `parseError(response, bodyText)` codebuddy-cn.js / codebuddy-intl.js
/// (identik di kedua file asal). Dipakai sebagai method inherent executor.
pub fn codebuddy_parse_error(status: u16, body_text: &str) -> JsonValue {
    if !body_text.is_empty() {
        if let Ok(data) = serde_json::from_str::<JsonValue>(body_text) {
            let msg = error_msg(&data);
            let code_6004 = data.get("code").and_then(JsonValue::as_i64) == Some(6004);
            let freq_limit = {
                let lower = msg.to_lowercase();
                lower.contains("超出频率限制")
                    || lower.contains("frequency limit")
                    || lower.contains("限额")
            };
            if code_6004 || freq_limit {
                let resets_at_ms = parse_reset_timestamp_ms(msg);
                let mut out = Map::new();
                out.insert("status".to_string(), json!(429));
                out.insert(
                    "message".to_string(),
                    if msg.is_empty() {
                        JsonValue::String("CodeBuddy frequency limit (6004)".to_string())
                    } else {
                        JsonValue::String(msg.to_string())
                    },
                );
                out.insert(
                    "resetsAtMs".to_string(),
                    resets_at_ms.map(JsonValue::from).unwrap_or(JsonValue::Null),
                );
                return JsonValue::Object(out);
            }
        }
    }
    BaseExecutor::parse_error(status, body_text)
}

/// `CodeBuddyExecutor` (codebuddy-cn.js) — `DefaultExecutor("codebuddy-cn")`
/// dengan override `execute`/`transformRequest`/`parseError` persis asal.
#[derive(Clone)]
pub struct CodeBuddyExecutor {
    pub inner: DefaultExecutor,
}

impl CodeBuddyExecutor {
    /// `constructor()`: `super("codebuddy-cn")`.
    pub fn new() -> Self {
        CodeBuddyExecutor {
            inner: DefaultExecutor::new("codebuddy-cn"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut transformed = self.inner.transform_request(model, body, stream, credentials);
        if let Some(obj) = transformed.as_object_mut() {
            obj.insert("stream".to_string(), JsonValue::Bool(true));
        }

        // Tencent's content filter flags CLI agent system prompts... (asal).
        let Some(messages) = transformed.get("messages").and_then(JsonValue::as_array) else {
            return apply_reasoning_params(transformed);
        };
        let new_messages: Vec<JsonValue> = messages
            .iter()
            .map(|message| {
                if !message.is_object() || message.get("role").and_then(JsonValue::as_str) != Some("system") {
                    return message.clone();
                }
                let content = message.get("content");
                let text = flatten_content(content);
                if text.is_empty() {
                    return message.clone();
                }
                if js_len_utf16(&text) > 2000 || agent_pattern_test(&text) {
                    let mut next = message.clone();
                    if let Some(obj) = next.as_object_mut() {
                        let replacement = match content {
                            Some(JsonValue::String(_)) => JsonValue::String(NEUTRAL_PROMPT.to_string()),
                            _ => json!([{ "type": "text", "text": NEUTRAL_PROMPT }]),
                        };
                        obj.insert("content".to_string(), replacement);
                    }
                    return next;
                }
                message.clone()
            })
            .collect();
        if let Some(obj) = transformed.as_object_mut() {
            obj.insert("messages".to_string(), JsonValue::Array(new_messages));
        }
        apply_reasoning_params(transformed)
    }

    /// `parseError(response, bodyText)` asal.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        codebuddy_parse_error(status, body_text)
    }

    /// `execute(args)` asal: delegasi super, lalu normalize stream hanya
    /// bila response sukses + content-type event-stream.
    async fn execute_normalized(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream ke
        // body object sebelum dispatch (transformRequest menimpa stream=true).
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.inner.clone();
        let this = self.clone();
        let result = self
            .inner
            .base
            .execute_with(
                super::base::ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
                },
                move |m, b, s, c| this.transform_request(m, b, s, c),
            )
            .await?;
        Ok(normalize_response(result.response))
    }
}

/// `eff === "none" || eff === "off"` -> hapus; truthy lain ->
/// `reasoning_summary = "auto"` (codebuddy-cn.js baris 70-77 asal).
fn apply_reasoning_params(mut transformed: JsonValue) -> JsonValue {
    let eff = transformed.get("reasoning_effort").cloned();
    let eff_str = eff.as_ref().and_then(JsonValue::as_str);
    if eff_str == Some("none") || eff_str == Some("off") {
        if let Some(obj) = transformed.as_object_mut() {
            obj.remove("reasoning_effort");
        }
    } else if js_truthy_value(eff.as_ref()) {
        if let Some(obj) = transformed.as_object_mut() {
            obj.insert(
                "reasoning_summary".to_string(),
                JsonValue::String("auto".to_string()),
            );
        }
    }
    transformed
}

/// Truthiness JS untuk nilai JSON.
pub(crate) fn js_truthy_value(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(JsonValue::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// Gate `execute` asal: `response.ok && response.body &&
/// content-type.includes("text/event-stream")` -> normalize stream +
/// hapus content-length/content-encoding.
fn normalize_response(response: reqwest::Response) -> reqwest::Response {
    let status = response.status();
    if !status.is_success() {
        return response;
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !content_type.contains("text/event-stream") {
        return response;
    }
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in response.headers().iter() {
        if name.as_str().eq_ignore_ascii_case("content-length")
            || name.as_str().eq_ignore_ascii_case("content-encoding")
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    let normalized = normalize_codebuddy_stream(response.bytes_stream());
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in headers.iter() {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    // reqwest::Response hanya bisa dibangun dari http::Response<reqwest::Body>;
    // stream hasil normalize dibungkus wrap_stream (error stream hilir
    // menjadi error baca, sama seperti TransformStream asal yang reject).
    let body = reqwest::Body::wrap_stream(normalized);
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for CodeBuddyExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_normalized(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_normalized(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/codebuddy-cn.js"
}
