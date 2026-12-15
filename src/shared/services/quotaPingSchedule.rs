//! Port 1:1 dari 9router `src/shared/services/quotaPingSchedule.js` (158 baris).
//!
//! Anchored ping schedule: fires pings at fixed local wall-clock slots instead
//! of (or on top of) the reactive "ping right after reset" behaviour.
//! With anchor 09:30, a 5h window and 3 slots/day the schedule is
//! 09:30 / 14:30 / 19:30 local time — the overnight gap is what re-aligns the
//! next day back onto the 09:30 anchor, since 24h is not a multiple of 5h.
//!
//! Perbedaan yang dipaksa port (zona waktu bernama):
//! JS memakai `Intl.DateTimeFormat` (ICU + tzdata OS). Rust tidak membawa
//! ICU; zona bernama dibaca dari basis data zona sistem lokal
//! (`/usr/share/zoneinfo/<nama>`, format TZif) dengan parser minimal di
//! file ini. Validasi zona = berkasnya ada dan dapat diurai; kegagalan
//! sama-sama berarti "zonanya tidak valid" persis cabang catch JS.
//! Zona "UTC" selalu valid (offset 0). `getLocalTimezone()` memakai nama
//! zona sistem operasi (`/etc/localtime` symlink / env `TZ`).

#![allow(dead_code)]

use chrono::{DateTime, Datelike, NaiveDateTime, Utc};
use serde_json::{json, Value};

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

/// `SLOT_GRACE_MS` asal: fire a slot that came due while the process was
/// down/busy, but never a stale one.
pub const SLOT_GRACE_MS: i64 = 30 * 60 * 1000;

/// `PING_SCHEDULE_DEFAULTS` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct PingScheduleDefaults {
    pub anchor: &'static str,
    pub timezone: String,
    pub window_hours: f64,
    pub slots_per_day: i64,
}

pub fn ping_schedule_defaults() -> PingScheduleDefaults {
    PingScheduleDefaults {
        anchor: "09:30",
        timezone: get_local_timezone(),
        window_hours: 5.0,
        slots_per_day: 3,
    }
}

/// `getLocalTimezone()` asal.
pub fn get_local_timezone() -> String {
    local_timezone_name().unwrap_or_else(|| "UTC".to_string())
}

fn local_timezone_name() -> Option<String> {
    // $TZ menang (dengan awalan ':' dibuang seperti libc).
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim().trim_start_matches(':');
        if !tz.is_empty() && !tz.starts_with('/') && is_valid_timezone(tz) {
            return Some(tz.to_string());
        }
        if !tz.is_empty() && !tz.starts_with('/') {
            // Nama TZ POSIX tidak terverifikasi di sini; JS Intl tetap
            // mengembalikan nama IANA sistem — fallback di bawah.
            let _ = tz;
        }
    }
    // /etc/localtime adalah symlink ke …/zoneinfo/<Nama> di kebanyakan distro.
    if let Ok(target) = std::fs::read_link("/etc/localtime") {
        let s = target.to_string_lossy();
        if let Some(pos) = s.rfind("zoneinfo/") {
            let name = &s[pos + "zoneinfo/".len()..];
            if is_valid_timezone(name) {
                return Some(name.to_string());
            }
        }
    }
    None
}

// ── Basis data zona sistem (TZif) ────────────────────────────────────────────

#[derive(Debug, Clone)]
struct TzifTransition {
    at: i64, // epoch detik UTC
    offset_sec: i64,
}

#[derive(Debug, Clone)]
struct Tzif {
    transitions: Vec<TzifTransition>,
    /// Offset untuk waktu sebelum transisi pertama / setelah terakhir
    /// (tipe default TZif: tt_isdst=0 pertama, atau indeks 0).
    default_offset_sec: i64,
}

/// Baca berkas TZif `/usr/share/zoneinfo/<name>`; `None` bila tidak ada /
/// rusak / traversal keluar direktori zona.
fn load_tzif(name: &str) -> Option<Tzif> {
    if name.is_empty() || name.contains("..") || name.starts_with('/') {
        return None;
    }
    let path = format!("/usr/share/zoneinfo/{name}");
    let bytes = std::fs::read(&path).ok()?;
    parse_tzif(&bytes)
}

fn be32(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn be64(b: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn parse_tzif(b: &[u8]) -> Option<Tzif> {
    if b.get(0..4)? != b"TZif" {
        return None;
    }
    let version = *b.get(4)?;
    // Header v1: 6 hitungan be32 mulai offset 20.
    let counts = |off: usize| -> Option<(usize, usize, usize, usize, usize, usize)> {
        Some((
            be32(b, off + 0)? as usize,  // isutcnt
            be32(b, off + 4)? as usize,  // isstdcnt
            be32(b, off + 8)? as usize,  // leapcnt
            be32(b, off + 12)? as usize, // timecnt
            be32(b, off + 16)? as usize, // typecnt
            be32(b, off + 20)? as usize, // charcnt
        ))
    };
    let (_isut, _isstd, leapcnt, timecnt, typecnt, charcnt) = counts(20)?;
    // Blok v1 selalu ada; v2+ punya blok kedua be64 setelahnya.
    let v1_len = 44 + timecnt * 4 + timecnt + typecnt * 6 + charcnt + leapcnt * 8 + _isut + _isstd;
    let (hdr, tsize) = if version >= b'2' {
        // Lewati blok v1, baca header kedua.
        let off2 = v1_len;
        if b.get(off2..off2 + 4)? != b"TZif" {
            return None;
        }
        (counts(off2 + 20)?, 8usize)
    } else {
        (counts(20)?, 4usize)
    };
    let (_isut, _isstd, _leap, timecnt, typecnt, _charcnt) = hdr;
    let base = if version >= b'2' { v1_len + 44 } else { 44 };
    let mut times: Vec<i64> = Vec::with_capacity(timecnt);
    let mut idxs: Vec<u8> = Vec::with_capacity(timecnt);
    for i in 0..timecnt {
        let at = base + i * tsize;
        times.push(if tsize == 8 { be64(b, at)? } else { be32(b, at)? as i64 });
    }
    let idx_base = base + timecnt * tsize;
    for i in 0..timecnt {
        idxs.push(*b.get(idx_base + i)?);
    }
    let type_base = idx_base + timecnt;
    let mut offsets: Vec<i64> = Vec::with_capacity(typecnt);
    let mut isdst: Vec<u8> = Vec::with_capacity(typecnt);
    for i in 0..typecnt {
        let at = type_base + i * 6;
        offsets.push(be32(b, at)? as i64);
        isdst.push(*b.get(at + 4)?);
    }
    if timecnt == 0 || typecnt == 0 {
        return None;
    }
    // Tipe default TZif: tipe std pertama sebelum transisi pertama;
    // disederhanakan mengikuti glibc: indeks ttinfo dari transisi pertama,
    // fallback tipe non-DST pertama, lalu tipe 0.
    let mut default_idx = idxs[0] as usize;
    if timecnt > 0 {
        // Waktu sebelum transisi pertama memakai tipe "sebelumnya" —
        // glibc memilih ttinfo non-DST pertama yang juga dipakai sebelum
        // transisi pertama bila ada; pendekatan aman: bila transisi
        // pertama bertipe DST, cari tipe std pertama.
        if isdst.get(default_idx).copied().unwrap_or(0) != 0 && timecnt > 1 {
            if let Some(std_pos) = isdst.iter().position(|d| *d == 0) {
                default_idx = std_pos;
            }
        }
    }
    let default_offset_sec = *offsets.get(default_idx)?;
    let mut transitions = Vec::with_capacity(timecnt);
    for i in 0..timecnt {
        let off = *offsets.get(idxs[i] as usize)?;
        transitions.push(TzifTransition { at: times[i], offset_sec: off });
    }
    transitions.sort_by_key(|t| t.at);
    Some(Tzif { transitions, default_offset_sec })
}

fn tz_offset_sec(tzif: &Tzif, utc_ms: i64) -> i64 {
    let sec = utc_ms.div_euclid(1000);
    let mut offset = tzif.default_offset_sec;
    for tr in &tzif.transitions {
        if sec >= tr.at {
            offset = tr.offset_sec;
        } else {
            break;
        }
    }
    offset
}

/// `isValidTimezone(timezone)` asal — di Rust: nama dikenal basis data
/// zona sistem ("UTC" selalu valid).
pub fn is_valid_timezone(timezone: &str) -> bool {
    if timezone == "UTC" || timezone == "Etc/UTC" {
        return true;
    }
    load_tzif(timezone).is_some()
}

/// Offset zona (detik) pada epoch ms; `None` bila zona tidak valid.
fn zone_offset_sec(utc_ms: i64, timezone: &str) -> Option<i64> {
    if timezone == "UTC" || timezone == "Etc/UTC" {
        return Some(0);
    }
    let tzif = load_tzif(timezone)?;
    Some(tz_offset_sec(&tzif, utc_ms))
}

/// Komponen wall-clock di `timezone` untuk epoch ms (padanan
/// `zonedParts` asal via `Intl.DateTimeFormat`).
fn zoned_parts(utc_ms: i64, timezone: &str) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let offset = zone_offset_sec(utc_ms, timezone)?;
    let local_ms = utc_ms + offset * 1000;
    let dt = DateTime::from_timestamp_millis(local_ms)?;
    use chrono::Timelike;
    Some((
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    ))
}

/// Wall-clock time in `timezone` → UTC epoch ms (second pass covers DST
/// shifts) — padanan `zonedWallClockToUtcMs` asal.
fn zoned_wall_clock_to_utc_ms(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    timezone: &str,
) -> Option<i64> {
    let naive = DateTime::from_timestamp_millis(utc_naive_ms(year, month, day, hour, minute, 0)?)?;
    let naive_ms = naive.timestamp_millis();
    let offset = zone_offset_sec(naive_ms, timezone)?;
    let candidate = naive_ms - offset * 1000;
    let refined = zone_offset_sec(candidate, timezone)?;
    Some(if refined == offset { candidate } else { naive_ms - refined * 1000 })
}

fn utc_naive_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<i64> {
    let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?;
    let nd: NaiveDateTime = date.and_hms_opt(hour, minute, second)?;
    Some(DateTime::<Utc>::from_naive_utc_and_offset(nd, Utc).timestamp_millis())
}

// ── parseAnchor / normalize ───────────────────────────────────────────────────

/// `parseAnchor(anchor)` asal: `{ hour, minute }` atau null.
pub fn parse_anchor(anchor: &str) -> Option<(u32, u32)> {
    let s = anchor.trim();
    let (h, m) = s.split_once(':')?;
    if m.len() != 2 || h.is_empty() || h.len() > 2 {
        return None;
    }
    if !h.bytes().all(|c| c.is_ascii_digit()) || !m.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hour: u32 = h.parse().ok()?;
    let minute: u32 = m.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

/// `maxSlotsPerDay(windowHours)` asal.
pub fn max_slots_per_day(window_hours: f64) -> i64 {
    (24.0 / window_hours).floor().max(1.0) as i64
}

fn clamp_number(value: Option<f64>, fallback: f64, min: f64, max: f64) -> f64 {
    let parsed = match value {
        Some(v) if v.is_finite() => v,
        _ => return fallback,
    };
    parsed.min(max).max(min)
}

/// Jadwal ternormalisasi penuh (`normalizePingSchedule` asal).
#[derive(Debug, Clone, PartialEq)]
pub struct PingSchedule {
    pub enabled: bool,
    pub anchor: String,
    pub timezone: String,
    pub window_hours: f64,
    pub slots_per_day: i64,
}

impl PingSchedule {
    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "anchor": self.anchor,
            "timezone": self.timezone,
            "windowHours": self.window_hours,
            "slotsPerDay": self.slots_per_day,
        })
    }
}

/// `normalizePingSchedule(raw)` asal — jadwal penuh ter-default, atau
/// `None` bila absen/nonaktif/invalid.
pub fn normalize_ping_schedule(raw: Option<&Value>) -> Option<PingSchedule> {
    let raw = raw?;
    if raw.get("enabled").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let defaults = ping_schedule_defaults();
    let (ah, am) = parse_anchor(raw.get("anchor").and_then(Value::as_str).unwrap_or(""))
        .or_else(|| parse_anchor(defaults.anchor))?;
    let anchor = format!("{ah:02}:{am:02}");
    let tz_raw = raw.get("timezone").and_then(Value::as_str).unwrap_or("");
    let timezone = if is_valid_timezone(tz_raw) {
        tz_raw.to_string()
    } else {
        defaults.timezone.clone()
    };
    let window_hours = clamp_number(
        raw.get("windowHours").and_then(Value::as_f64),
        defaults.window_hours,
        0.5,
        24.0,
    );
    let slots_per_day = clamp_number(
        raw.get("slotsPerDay").and_then(Value::as_f64),
        defaults.slots_per_day as f64,
        1.0,
        max_slots_per_day(window_hours) as f64,
    )
    .round() as i64;
    Some(PingSchedule {
        enabled: true,
        anchor,
        timezone,
        window_hours,
        slots_per_day,
    })
}

// ── Slots ─────────────────────────────────────────────────────────────────────

/// Satu slot jadwal (`{ key, index, at }` asal; `at` = epoch ms).
#[derive(Debug, Clone, PartialEq)]
pub struct PingSlot {
    pub key: String,
    pub index: i64,
    pub at: i64,
}

fn slot_key(anchor_day_ms: i64, timezone: &str, index: i64) -> Option<String> {
    let (y, mo, d, _, _, _) = zoned_parts(anchor_day_ms, timezone)?;
    Some(format!("{y}-{mo:02}-{d:02}#{index}"))
}

/// All slots belonging to the anchor day that contains `anchor_day_ms`.
fn slots_for_anchor_day(schedule: &PingSchedule, anchor_day_ms: i64) -> Vec<PingSlot> {
    let Some((hour, minute)) = parse_anchor(&schedule.anchor) else { return Vec::new() };
    let Some((y, mo, d, _, _, _)) = zoned_parts(anchor_day_ms, &schedule.timezone) else {
        return Vec::new();
    };
    let Some(first_at) = zoned_wall_clock_to_utc_ms(y, mo, d, hour, minute, &schedule.timezone)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..schedule.slots_per_day {
        let Some(key) = slot_key(anchor_day_ms, &schedule.timezone, index) else { continue };
        out.push(PingSlot {
            key,
            index,
            at: first_at + index * (schedule.window_hours * HOUR_MS as f64) as i64,
        });
    }
    out
}

/// `getScheduleSlots(schedule, nowMs)` asal — slot kemarin + hari ini +
/// besok (hari anchor), terurut naik. `schedule` boleh mentah; dinormalisasi
/// di dalam persis asal.
pub fn get_schedule_slots(schedule: &Value, now_ms: i64) -> Vec<PingSlot> {
    let Some(normalized) = normalize_ping_schedule(Some(schedule)) else {
        return Vec::new();
    };
    get_schedule_slots_normalized(&normalized, now_ms)
}

pub fn get_schedule_slots_normalized(schedule: &PingSchedule, now_ms: i64) -> Vec<PingSlot> {
    let mut out = Vec::new();
    out.extend(slots_for_anchor_day(schedule, now_ms - DAY_MS));
    out.extend(slots_for_anchor_day(schedule, now_ms));
    out.extend(slots_for_anchor_day(schedule, now_ms + DAY_MS));
    out.sort_by_key(|s| s.at);
    out
}

/// `getDuePingSlot(schedule, nowMs, graceMs)` asal — slot terbaru yang
/// sudah jatuh tempo dan masih di dalam jendela grace.
pub fn get_due_ping_slot(schedule: &Value, now_ms: i64, grace_ms: i64) -> Option<PingSlot> {
    get_schedule_slots(schedule, now_ms)
        .into_iter()
        .filter(|s| s.at <= now_ms && now_ms - s.at <= grace_ms)
        .last()
}

pub fn get_due_ping_slot_normalized(schedule: &PingSchedule, now_ms: i64, grace_ms: i64) -> Option<PingSlot> {
    get_schedule_slots_normalized(schedule, now_ms)
        .into_iter()
        .filter(|s| s.at <= now_ms && now_ms - s.at <= grace_ms)
        .last()
}

/// `getNextPingSlot(schedule, nowMs)` asal.
pub fn get_next_ping_slot(schedule: &Value, now_ms: i64) -> Option<PingSlot> {
    get_schedule_slots(schedule, now_ms)
        .into_iter()
        .find(|s| s.at > now_ms)
}

/// `getScheduleSlotLabels(schedule)` asal — pratinjau "09:30 → 14:30 → 19:30".
pub fn get_schedule_slot_labels(schedule: &Value) -> Vec<String> {
    let Some(normalized) = normalize_ping_schedule(Some(schedule)) else {
        return Vec::new();
    };
    let Some((hour, minute)) = parse_anchor(&normalized.anchor) else { return Vec::new() };
    let start_minutes = hour as i64 * 60 + minute as i64;
    (0..normalized.slots_per_day)
        .map(|index| {
            let total = (start_minutes + (index as f64 * normalized.window_hours * 60.0).round() as i64).rem_euclid(1440);
            format!("{:02}:{:02}", total / 60, total % 60)
        })
        .collect()
}

pub fn module_name() -> &'static str {
    "src/shared/services/quotaPingSchedule.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc_ms(y: i32, m: u32, d: u32, h: u32, mi: u32) -> i64 {
        utc_naive_ms(y, m, d, h, mi, 0).unwrap()
    }

    #[test]
    fn parse_anchor_rules() {
        assert_eq!(parse_anchor("09:30"), Some((9, 30)));
        assert_eq!(parse_anchor(" 9:05 "), Some((9, 5)));
        assert_eq!(parse_anchor("24:00"), None);
        assert_eq!(parse_anchor("09:60"), None);
        assert_eq!(parse_anchor("9:5"), None);
        assert_eq!(parse_anchor(""), None);
    }

    #[test]
    fn normalize_defaults_and_clamps() {
        assert!(normalize_ping_schedule(None).is_none());
        assert!(normalize_ping_schedule(Some(&json!({}))).is_none());
        let s = normalize_ping_schedule(Some(&json!({
            "enabled": true, "anchor": "bad", "timezone": "Nope/Nowhere",
            "windowHours": 100, "slotsPerDay": 99
        })))
        .unwrap();
        assert_eq!(s.anchor, "09:30");
        assert_eq!(s.window_hours, 24.0);
        assert_eq!(s.slots_per_day, 1); // maxSlotsPerDay(24) = 1
        let s2 = normalize_ping_schedule(Some(&json!({
            "enabled": true, "anchor": "08:00", "timezone": "UTC",
            "windowHours": 5, "slotsPerDay": 3
        })))
        .unwrap();
        assert_eq!(s2.timezone, "UTC");
        assert_eq!(get_schedule_slot_labels(&s2.to_json()), vec!["08:00", "13:00", "18:00"]);
    }

    #[test]
    fn slots_utc_anchor_0930() {
        let s = json!({
            "enabled": true, "anchor": "09:30", "timezone": "UTC",
            "windowHours": 5, "slotsPerDay": 3
        });
        // 2026-12-15T10:00Z — slot 09:30 hari ini sudah due (di dalam grace 30m? 10:00-09:30=30m pas).
        let now = utc_ms(2026, 12, 15, 10, 0);
        let due = get_due_ping_slot(&s, now, SLOT_GRACE_MS).unwrap();
        assert_eq!(due.key, "2026-12-15#0");
        assert_eq!(due.at, utc_ms(2026, 12, 15, 9, 30));
        // Di luar grace (11:00) → tidak ada slot due; slot berikutnya 14:30.
        let later = utc_ms(2026, 12, 15, 11, 0);
        assert!(get_due_ping_slot(&s, later, SLOT_GRACE_MS).is_none());
        let next = get_next_ping_slot(&s, later).unwrap();
        assert_eq!(next.at, utc_ms(2026, 12, 15, 14, 30));
    }

    #[test]
    fn invalid_timezone_falls_back_to_local_default() {
        let s = normalize_ping_schedule(Some(&json!({ "enabled": true, "timezone": "Mars/Olympus" }))).unwrap();
        // Default = zona lokal sistem (atau UTC bila tak terdeteksi) — bukan nilai rusak.
        assert!(!s.timezone.is_empty() && s.timezone != "Mars/Olympus");
    }
}
