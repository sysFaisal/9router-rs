//! Port dari 9router `cli/src/cli/utils/format.js` v0.5.123.

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/format.js"
}

/// Port `truncate(text, maxLength)`.
/// JS: `text.length <= maxLength` kembalikan apa adanya; selain itu potong
/// `maxLength - 3` char + `"..."`. `maxLength < 3` adalah kasus tepi JS
/// (`substring(0, negatif)` = `""` -> hanya `"..."`); dipertahankan.
pub fn truncate(text: &str, max_length: usize) -> String {
    if text.chars().count() <= max_length {
        return text.to_string();
    }
    let keep = max_length.saturating_sub(3);
    let head: String = text.chars().take(keep).collect();
    format!("{head}...")
}

/// Port `maskKey(key)`: tampilkan 4 char pertama + terakhir, tengah `*`.
/// Key kosong / < 8 char -> `"***"`.
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 8 {
        return "***".to_string();
    }
    let first: String = chars[..4].iter().collect();
    let last: String = chars[chars.len() - 4..].iter().collect();
    format!("{first}{}{last}", "*".repeat(chars.len() - 8))
}

/// Port `formatDate(date)`: `YYYY-MM-DD HH:mm:ss` (lokal).
/// Input JS bisa `Date | string | number`; di Rust terima epoch-ms dan
/// string ISO-8601. Gagal parse -> `"Invalid Date"`.
pub fn format_date(input: DateInput<'_>) -> String {
    match parse_date_input(input) {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => "Invalid Date".to_string(),
    }
}

/// Input untuk [`format_date`] / [`get_relative_time`].
#[derive(Debug, Clone, Copy)]
pub enum DateInput<'a> {
    /// Epoch milliseconds (JS `number`/`Date.getTime()`).
    EpochMs(i64),
    /// String ISO-8601 (JS `string`).
    Iso(&'a str),
}

fn parse_date_input(input: DateInput<'_>) -> Option<chrono::DateTime<chrono::Local>> {
    match input {
        DateInput::EpochMs(ms) => chrono::DateTime::from_timestamp_millis(ms)
            .map(|dt| dt.with_timezone(&chrono::Local)),
        DateInput::Iso(s) => {
            let s = s.trim();
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                return Some(dt.with_timezone(&chrono::Local));
            }
            // JS `new Date("2024-01-15")` / `"2024-01-15 10:30:00"`.
            for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d"] {
                if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
                    return Some(ndt.and_local_timezone(chrono::Local).single()?);
                }
            }
            None
        }
    }
}

/// Port `formatNumber(num)`: pemisah ribuan `en-US`. NaN/non-finite -> `"0"`.
pub fn format_number(num: f64) -> String {
    if !num.is_finite() {
        return "0".to_string();
    }
    // JS `toLocaleString("en-US")` memakai maks 3 digit desimal.
    let rounded = (num * 1000.0).round() / 1000.0;
    let negative = rounded < 0.0;
    let abs = rounded.abs();
    let int_part = abs.trunc() as u64;
    let frac = abs.fract();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&group_thousands(int_part));
    if frac > 0.0 {
        let mut frac_str = format!("{frac:.3}");
        frac_str.drain(..2); // buang "0." -> sisa digit desimal saja
        while frac_str.ends_with('0') {
            frac_str.pop();
        }
        if !frac_str.is_empty() {
            out.push('.');
            out.push_str(&frac_str);
        }
    }
    out
}

fn group_thousands(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let mut groups: Vec<String> = Vec::new();
    while n > 0 {
        let group = n % 1000;
        n /= 1000;
        if n > 0 {
            groups.push(format!("{group:03}"));
        } else {
            groups.push(group.to_string());
        }
    }
    groups.reverse();
    groups.join(",")
}

/// Port `formatBytes(bytes)`: unit B/KB/MB/GB/TB, 2 digit desimal.
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes < 0.0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes;
    let mut unit_index = 0usize;
    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }
    format!("{size:.2} {}", UNITS[unit_index])
}

/// Port `getRelativeTime(date)`: "just now", "N minute(s) ago", dst.
pub fn get_relative_time(input: DateInput<'_>) -> String {
    let Some(d) = parse_date_input(input) else {
        return "Invalid Date".to_string();
    };
    get_relative_time_to(d, chrono::Local::now())
}

fn get_relative_time_to(d: chrono::DateTime<chrono::Local>, now: chrono::DateTime<chrono::Local>) -> String {
    let diff_ms = now.signed_duration_since(d).num_milliseconds();
    let diff_sec = diff_ms.div_euclid(1000);
    let diff_min = diff_sec.div_euclid(60);
    let diff_hour = diff_min.div_euclid(60);
    let diff_day = diff_hour.div_euclid(24);
    let diff_month = diff_day.div_euclid(30);
    let diff_year = diff_day.div_euclid(365);

    if diff_sec < 60 {
        "just now".to_string()
    } else if diff_min < 60 {
        format!("{diff_min} minute{} ago", if diff_min > 1 { "s" } else { "" })
    } else if diff_hour < 24 {
        format!("{diff_hour} hour{} ago", if diff_hour > 1 { "s" } else { "" })
    } else if diff_day < 30 {
        format!("{diff_day} day{} ago", if diff_day > 1 { "s" } else { "" })
    } else if diff_month < 12 {
        format!("{diff_month} month{} ago", if diff_month > 1 { "s" } else { "" })
    } else {
        format!("{diff_year} year{} ago", if diff_year > 1 { "s" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_behaviour() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 8), "hello...");
        assert_eq!(truncate("hello", 3), "...");
        assert_eq!(truncate("", 0), "");
    }

    #[test]
    fn mask_key_behaviour() {
        assert_eq!(mask_key(""), "***");
        assert_eq!(mask_key("short12"), "***");
        assert_eq!(mask_key("12345678"), "12345678");
        assert_eq!(mask_key("1234567890"), "1234**7890");
    }

    #[test]
    fn number_and_bytes_behaviour() {
        assert_eq!(format_number(f64::NAN), "0");
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(1234567.0), "1,234,567");
        assert_eq!(format_number(-1234.5), "-1,234.5");
        assert_eq!(format_bytes(-1.0), "0 B");
        assert_eq!(format_bytes(512.0), "512.00 B");
        assert_eq!(format_bytes(2048.0), "2.00 KB");
    }

    #[test]
    fn date_behaviour() {
        assert_eq!(format_date(DateInput::Iso("bukan-tanggal")), "Invalid Date");
        assert_eq!(get_relative_time(DateInput::Iso("bukan-tanggal")), "Invalid Date");
        let epoch = DateInput::EpochMs(1_700_000_000_000);
        assert!(format_date(epoch).starts_with("2023-"));
        let now = chrono::Local::now();
        assert_eq!(get_relative_time_to(now, now), "just now");
        let two_min_ago = now - chrono::Duration::minutes(2);
        assert_eq!(get_relative_time_to(two_min_ago, now), "2 minutes ago");
    }
}
