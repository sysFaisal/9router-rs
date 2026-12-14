//! Port 1:1 dari 9router `src/lib/pxpipe/events.js` (125 baris).
//!
//! Mapping nama: `appendPxpipeEvent -> append_pxpipe_event`,
//! `readPxpipeEvents -> read_pxpipe_events`, `getPxpipeStats ->
//! get_pxpipe_stats`; privat: `ensureDir`, `emptyTotals`, `accumulate`,
//! `finalize` -> snake_case sama.
//! `PXPIPE_DIR` asal dari `./install.js` — di sini
//! `crate::stub_lib_pxpipe_install::pxpipe_dir_pub()`.
//! Append fire-and-forget sama (error ditelan). Rotasi file >5MB sama.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn events_file() -> PathBuf {
    crate::stub_lib_pxpipe_install::pxpipe_dir_pub().join("events.jsonl")
}

fn rotated_file() -> PathBuf {
    crate::stub_lib_pxpipe_install::pxpipe_dir_pub().join("events.jsonl.1")
}

fn ensure_dir() {
    let dir = crate::stub_lib_pxpipe_install::pxpipe_dir_pub();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
}

// Fire-and-forget: stats must never break the request path.
pub fn append_pxpipe_event(event: &Value) {
    let file = events_file();
    let rotated = rotated_file();
    ensure_dir();
    if let Ok(mut obj) = event.as_object().cloned().ok_or(()) {
        // { ts: Date.now(), ...event }
        let mut merged = Map::new();
        merged.insert("ts".to_string(), json!(now_ms()));
        for (k, v) in obj.into_iter() {
            merged.insert(k, v);
        }
        let line = format!("{}\n", Value::Object(merged));
        if let Ok(stat) = std::fs::metadata(&file) {
            if stat.len() > MAX_FILE_BYTES {
                let _ = std::fs::rename(&file, &rotated);
            }
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `readPxpipeEvents({ sinceMs = null, limit = null } = {})`.
pub fn read_pxpipe_events(since_ms: Option<i64>, limit: Option<usize>) -> Vec<Value> {
    let mut events: Vec<Value> = Vec::new();
    for file in [rotated_file(), events_file()] {
        if !file.exists() {
            continue;
        }
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(_) => continue,
        };
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            if let Ok(ev) = serde_json::from_str::<Value>(line) {
                if let Some(since) = since_ms {
                    let ts = ev.get("ts").and_then(Value::as_i64).unwrap_or(0);
                    if ts < since {
                        continue;
                    }
                }
                events.push(ev);
            }
        }
    }
    events.sort_by_key(|e| e.get("ts").and_then(Value::as_i64).unwrap_or(0));
    match limit {
        Some(n) if n > 0 => {
            let start = events.len().saturating_sub(n);
            events[start..].to_vec()
        }
        _ => events,
    }
}

fn empty_totals() -> Value {
    json!({
        "requests": 0, "compressed": 0, "bypassed": 0, "errors": 0,
        "tokensBeforeEst": 0, "tokensAfterEst": 0, "tokensSavedEst": 0, "savedPct": 0,
        "imagesGenerated": 0, "compressionTimeMs": 0, "avgCompressionMs": 0,
    })
}

fn num(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn accumulate(totals: &mut Value, ev: &Value) {
    fn get(totals: &Value, k: &str) -> i64 {
        totals.get(k).and_then(Value::as_i64).unwrap_or(0)
    }
    fn set(t: &mut Value, k: &str, val: i64) {
        if let Value::Object(m) = t {
            m.insert(k.to_string(), json!(val));
        }
    }
    set(totals, "requests", get(totals, "requests") + 1);
    let applied = ev.get("applied").and_then(Value::as_bool) == Some(true);
    if applied {
        set(totals, "compressed", get(totals, "compressed") + 1);
        set(totals, "tokensBeforeEst", get(totals, "tokensBeforeEst") + num(ev, "tokensBeforeEst"));
        set(totals, "tokensAfterEst", get(totals, "tokensAfterEst") + num(ev, "tokensAfterEst"));
        set(totals, "tokensSavedEst", get(totals, "tokensSavedEst") + num(ev, "tokensSavedEst"));
        set(totals, "imagesGenerated", get(totals, "imagesGenerated") + num(ev, "imageCount"));
        set(totals, "compressionTimeMs", get(totals, "compressionTimeMs") + num(ev, "durationMs"));
    } else if ev.get("reason").and_then(Value::as_str) == Some("transform_error")
        || ev.get("reason").and_then(Value::as_str) == Some("timeout")
    {
        set(totals, "errors", get(totals, "errors") + 1);
    } else {
        set(totals, "bypassed", get(totals, "bypassed") + 1);
    }
}

fn finalize(totals: &mut Value) -> Value {
    let before = num(totals, "tokensBeforeEst");
    let saved = num(totals, "tokensSavedEst") as f64;
    let saved_pct = if before > 0 {
        let v = (saved / before as f64 * 100.0 * 100.0).round() / 100.0;
        json!(v)
    } else {
        json!(0)
    };
    let compressed = num(totals, "compressed");
    let avg = if compressed > 0 {
        json!((num(totals, "compressionTimeMs") as f64 / compressed as f64).round() as i64)
    } else {
        json!(0)
    };
    if let Value::Object(m) = totals {
        m.insert("savedPct".to_string(), saved_pct);
        m.insert("avgCompressionMs".to_string(), avg);
    }
    totals.clone()
}

fn start_of_day_ms(now: i64) -> i64 {
    // new Date(new Date(now).setHours(0,0,0,0)).getTime() — lokal sistem.
    // ponytail: JS memakai zona waktu lokal proses; Rust std tanpa tz
    // memakai hari UTC — beda hanya pada jam-jam pertama setelah tengah
    // malam lokal non-UTC. Upgrade: crate chrono bila diizinkan.
    now - now.rem_euclid(DAY_MS)
}

fn day_key(ts_ms: i64) -> String {
    // new Date(ts).toISOString().slice(0,10)
    let days = ts_ms.div_euclid(DAY_MS);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// Aggregated stats for the dashboard: all-time + windowed totals, a daily
// tokens-saved timeline (last `timelineDays`), and the most recent events.
pub fn get_pxpipe_stats(timeline_days: usize, recent_limit: usize) -> Value {
    get_pxpipe_stats_at(&read_pxpipe_events(None, None), timeline_days, recent_limit, now_ms())
}

pub fn get_pxpipe_stats_at(events: &[Value], timeline_days: usize, recent_limit: usize, now: i64) -> Value {
    let start_of_today = start_of_day_ms(now);

    let mut windows: Map<String, Value> = Map::new();
    for key in ["all", "today", "yesterday", "last7d", "last30d"] {
        windows.insert(key.to_string(), empty_totals());
    }

    // Timeline buckets (urutan i = days-1 .. 0 sama asal).
    let mut timeline: Vec<Value> = Vec::new();
    let mut bucket_index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for i in (1..=timeline_days).rev() {
        let day_start = start_of_today - (i as i64 - 1) * DAY_MS;
        let key = day_key(day_start);
        bucket_index.insert(key.clone(), timeline.len());
        timeline.push(json!({"date": key, "tokensSavedEst": 0, "compressed": 0, "requests": 0}));
    }

    for ev in events {
        let ts = num(ev, "ts");
        accumulate(windows.get_mut("all").unwrap(), ev);
        if ts >= start_of_today {
            accumulate(windows.get_mut("today").unwrap(), ev);
        } else if ts >= start_of_today - DAY_MS {
            accumulate(windows.get_mut("yesterday").unwrap(), ev);
        }
        if ts >= now - 7 * DAY_MS {
            accumulate(windows.get_mut("last7d").unwrap(), ev);
        }
        if ts >= now - 30 * DAY_MS {
            accumulate(windows.get_mut("last30d").unwrap(), ev);
        }

        let key = day_key(ts);
        if let Some(&idx) = bucket_index.get(&key) {
            let bucket = &mut timeline[idx];
            let applied = ev.get("applied").and_then(Value::as_bool) == Some(true);
            if let Value::Object(m) = bucket {
                let req = m.get("requests").and_then(Value::as_i64).unwrap_or(0);
                m.insert("requests".to_string(), json!(req + 1));
                if applied {
                    let comp = m.get("compressed").and_then(Value::as_i64).unwrap_or(0);
                    m.insert("compressed".to_string(), json!(comp + 1));
                    let saved = m.get("tokensSavedEst").and_then(Value::as_i64).unwrap_or(0);
                    m.insert("tokensSavedEst".to_string(), json!(saved + num(ev, "tokensSavedEst")));
                }
            }
        }
    }

    let mut windows_out = Map::new();
    for (k, mut v) in windows {
        windows_out.insert(k, finalize(&mut v));
    }

    let recent: Vec<Value> = {
        let n = recent_limit.min(events.len());
        events[events.len() - n..].iter().rev().cloned().collect()
    };

    json!({
        "windows": windows_out,
        "timeline": timeline,
        "recent": recent,
    })
}

pub fn module_name() -> &'static str {
    "src/lib/pxpipe/events.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts: i64, applied: bool, reason: &str, before: i64, after: i64, saved: i64) -> Value {
        json!({"ts": ts, "applied": applied, "reason": reason, "tokensBeforeEst": before, "tokensAfterEst": after, "tokensSavedEst": saved, "imageCount": 2, "durationMs": 10})
    }

    #[test]
    fn stats_windows_and_timeline() {
        let now = 1_700_000_000_000i64; // 2023-11-14T22:13:20Z
        let today_start = start_of_day_ms(now);
        let events = vec![
            ev(today_start + 1000, true, "ok", 1000, 400, 600),
            ev(today_start - 1000, false, "timeout", 0, 0, 0),
            ev(today_start - DAY_MS - 1000, false, "too_large", 0, 0, 0),
        ];
        let stats = get_pxpipe_stats_at(&events, 3, 100, now);
        let w = &stats["windows"];
        assert_eq!(w["all"]["requests"], 3);
        assert_eq!(w["all"]["compressed"], 1);
        assert_eq!(w["all"]["errors"], 1);
        assert_eq!(w["all"]["bypassed"], 1);
        assert_eq!(w["all"]["tokensBeforeEst"], 1000);
        assert_eq!(w["all"]["savedPct"], 60.0);
        assert_eq!(w["all"]["avgCompressionMs"], 10);
        assert_eq!(w["today"]["requests"], 1);
        assert_eq!(w["yesterday"]["requests"], 1);
        let tl = stats["timeline"].as_array().unwrap();
        assert_eq!(tl.len(), 3);
        assert_eq!(stats["recent"].as_array().unwrap().len(), 3);
        // recent dibalik (terbaru dulu)
        assert_eq!(stats["recent"][0]["ts"], events[2]["ts"]);
    }

    #[test]
    fn empty_events_zeroed() {
        let stats = get_pxpipe_stats_at(&[], 30, 100, 1_700_000_000_000);
        assert_eq!(stats["windows"]["all"]["requests"], 0);
        assert_eq!(stats["timeline"].as_array().unwrap().len(), 30);
    }
}
