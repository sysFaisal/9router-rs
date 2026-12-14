//! Port 1:1 dari 9router `src/sse/utils/logger.js`.
//! JS name mapping: nextTag -> next_tag, tagForSession -> tag_for_session,
//! line -> line, errorLine -> error_line, fmtThink -> fmt_think,
//! debug/info/warn/error/request/response/stream -> sama (snake_case),
//! maskKey -> mask_key.
//!
//! ponytail: formatTime JS `toLocaleTimeString("en-US", {hour12:false})` ->
//! waktu lokal HH:MM:SS via chrono::Local (format sama, detik lokal OS).

#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};

pub const DEBUG: i32 = 0;
pub const INFO: i32 = 1;
pub const WARN: i32 = 2;
pub const ERROR: i32 = 3;

/// `LEVEL` asal: `LOG_LEVELS[process.env.LOG_LEVEL?.toUpperCase()] ?? INFO`.
fn level() -> i32 {
    match std::env::var("LOG_LEVEL") {
        Ok(v) => match v.to_uppercase().as_str() {
            "DEBUG" => DEBUG,
            "INFO" => INFO,
            "WARN" => WARN,
            "ERROR" => ERROR,
            _ => INFO,
        },
        Err(_) => INFO,
    }
}

fn format_time() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

/// `REQ_TAGS` asal.
pub const REQ_TAGS: [&str; 8] = ["🟢", "🔵", "🟣", "🟡", "🟠", "🔴", "⚪", "🟤"];
static TAG_CURSOR: AtomicUsize = AtomicUsize::new(0);

/// `nextTag()` asal.
pub fn next_tag() -> &'static str {
    let i = TAG_CURSOR.fetch_add(1, Ordering::SeqCst);
    REQ_TAGS[i % REQ_TAGS.len()]
}

/// `tagForSession(seed)` asal: `h = (h * 31 + charCode) | 0`
/// (JS charCodeAt = unit UTF-16; seed non-ASCII dibaca per unit UTF-16).
pub fn tag_for_session(seed: Option<&str>) -> &'static str {
    let Some(seed) = seed.filter(|s| !s.is_empty()) else {
        return next_tag();
    };
    let mut h: i32 = 0;
    for unit in seed.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(unit as i32);
    }
    REQ_TAGS[(h.unsigned_abs() as usize) % REQ_TAGS.len()]
}

/// `line(tag, symbol, message)` asal: senyap bila LEVEL > INFO.
pub fn line(tag: &str, symbol: &str, message: &str) {
    if level() > INFO {
        return;
    }
    println!("[{}] {} {} {}", format_time(), tag, symbol, message);
}

/// `errorLine(tag, symbol, message)` asal: selalu tercetak.
pub fn error_line(tag: &str, symbol: &str, message: &str) {
    println!("[{}] {} {} {}", format_time(), tag, symbol, message);
}

/// `fmtThink(intent)` asal: intent = { mode, budget?, level? }.
pub fn fmt_think(intent: Option<&serde_json::Value>) -> Option<String> {
    let intent = intent?;
    let mode = intent.get("mode")?.as_str()?;
    match mode {
        "none" => Some("off".to_string()),
        "auto" => Some("auto".to_string()),
        "budget" => {
            let budget = intent.get("budget").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if budget >= 1000.0 {
                Some(format!("{}k", (budget / 1000.0).round() as i64))
            } else if budget.fract() == 0.0 {
                Some(format!("{}", budget as i64))
            } else {
                Some(format!("{budget}"))
            }
        }
        "level" => intent.get("level").and_then(|v| v.as_str()).map(str::to_string),
        _ => None,
    }
}

fn format_data(data: Option<&serde_json::Value>) -> String {
    match data {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

fn has_data(data: Option<&serde_json::Value>) -> bool {
    !matches!(data, None | Some(serde_json::Value::Null))
}

pub fn debug(tag: &str, message: &str, data: Option<&serde_json::Value>) {
    if level() <= DEBUG {
        let extra = if has_data(data) { format!(" {}", format_data(data)) } else { String::new() };
        println!("[{}] 🔍 [{}] {}{}", format_time(), tag, message, extra);
    }
}

pub fn info(tag: &str, message: &str, data: Option<&serde_json::Value>) {
    if level() <= INFO {
        let extra = if has_data(data) { format!(" {}", format_data(data)) } else { String::new() };
        println!("[{}] ℹ️  [{}] {}{}", format_time(), tag, message, extra);
    }
}

pub fn warn(tag: &str, message: &str, data: Option<&serde_json::Value>) {
    if level() <= WARN {
        let extra = if has_data(data) { format!(" {}", format_data(data)) } else { String::new() };
        eprintln!("[{}] ⚠️  [{}] {}{}", format_time(), tag, message, extra);
    }
}

pub fn error(tag: &str, message: &str, data: Option<&serde_json::Value>) {
    if level() <= ERROR {
        let extra = if has_data(data) { format!(" {}", format_data(data)) } else { String::new() };
        println!("[{}] ❌ [{}] {}{}", format_time(), tag, message, extra);
    }
}

pub fn request(method: &str, path: &str, extra: Option<&serde_json::Value>) {
    let extra_s = if has_data(extra) { format!(" {}", format_data(extra)) } else { String::new() };
    println!("\x1b[36m[{}] 📥 {} {}{}\x1b[0m", format_time(), method, path, extra_s);
}

pub fn response(status: u16, duration_ms: u64, extra: Option<&serde_json::Value>) {
    let icon = if status < 400 { "📤" } else { "💥" };
    let extra_s = if has_data(extra) { format!(" {}", format_data(extra)) } else { String::new() };
    println!("[{}] {} {} ({}ms){}", format_time(), icon, status, duration_ms, extra_s);
}

pub fn stream(event: &str, data: Option<&serde_json::Value>) {
    let extra_s = if has_data(data) { format!(" {}", format_data(data)) } else { String::new() };
    println!("[{}] 🌊 [STREAM] {}{}", format_time(), event, extra_s);
}

/// `maskKey(key)` asal: <8 -> "***", else 4 awal + "..." + 4 akhir.
/// (Slice per char JS; kunci ASCII pada praktiknya.)
pub fn mask_key(key: &str) -> String {
    if key.chars().count() < 8 {
        return "***".to_string();
    }
    let chars: Vec<char> = key.chars().collect();
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}...{tail}")
}

pub fn module_name() -> &'static str {
    "src/sse/utils/logger.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_short() {
        assert_eq!(mask_key("short"), "***");
        assert_eq!(mask_key("12345678"), "1234...5678");
        assert_eq!(mask_key(""), "***");
    }

    #[test]
    fn tag_stable() {
        assert_eq!(tag_for_session(Some("sess-1")), tag_for_session(Some("sess-1")));
        let _ = next_tag();
    }

    #[test]
    fn fmt_budget() {
        assert_eq!(fmt_think(Some(&serde_json::json!({"mode":"none"}))).as_deref(), Some("off"));
        assert_eq!(fmt_think(Some(&serde_json::json!({"mode":"budget","budget":10000}))).as_deref(), Some("10k"));
        assert_eq!(fmt_think(None), None);
    }
}
