//! Port 1:1 dari 9router `open-sse/shared/qoder/queue.js` (224 baris).
//!
//! Mapping nama: `parseQoderQueueInfo -> parse_qoder_queue_info`,
//! `isQoderQueuedBody -> is_qoder_queued_body`,
//! `computeQoderQueueDelayMs -> compute_qoder_queue_delay_ms`,
//! `qoderQueueMaxWaitMs -> qoder_queue_max_wait_ms`,
//! `qoderQueueStatusUrl -> qoder_queue_status_url`,
//! `parseQoderQueueStatus -> parse_qoder_queue_status`.
//! Helper privat asal (`isPlainObject`, `toNumber`, `toString`, `toBool`,
//! `tryParse`, `walkObjects`) menjadi fn privat.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Input JS (`string | object`) menjadi `&JsonValue` (string JSON ditangani
//!   via `try_parse` yang sama) — pemanggil yang memegang string mentah wajib
//!   membungkusnya sebagai `JsonValue::String` terlebih dahulu, atau memakai
//!   `parse_qoder_queue_info_str`.
//! - `QoderQueueInfo` / `QoderQueueStatus` menggantikan object hasil parse
//!   (field opsional = `undefined` asal).
//! - `walkObjects` memakai antrian BFS dengan dedup string yang sama; dedup
//!   object per referensi JS tidak punya padanan — JSON tree dari
//!   `serde_json::Value` tidak bisa siklis tanpa `Rc` cycle buatan, jadi
//!   walk aman tanpa seen-set object.

#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};

use serde_json::Value as JsonValue;

pub const QODER_QUEUE_CODE: &str = "10605";
pub const QODER_MODEL_QUEUE_MAX_WAIT_ENV: &str = "QODER_MODEL_QUEUE_MAX_WAIT_MS";

// qodercli caps the wait at 1h; that is far too long for a gateway holding a
// client request. The queue clears in ~30s windows, so 3 minutes covers several
// of them and still returns a retryable error instead of hanging. Raise it with
// QODER_MODEL_QUEUE_MAX_WAIT_MS when the caller can afford to wait.
const DEFAULT_MAX_WAIT_MS: f64 = 600_000.0;
const DEFAULT_RETRY_MS: f64 = 30_000.0;
// A sub-second floor came from qodercli, but Qoder's queue now answers
// retryAfterSeconds:2 while still refusing the request. Replaying that fast
// makes the throttle worse, so the floor is a full retry interval.
const MIN_RETRY_MS: f64 = 15_000.0;
const MAX_RETRY_MS: f64 = 60_000.0;
// The queue-status endpoint can report isQueued:false while the inference call
// is still refused, so its hint is not trusted below the default interval.
const STATUS_HINT_FLOOR_MS: f64 = 30_000.0;

const NESTED_KEYS: &[&str] = &["error", "data", "body", "message", "cause", "result", "payload"];

fn is_plain_object(v: &JsonValue) -> bool {
    v.is_object()
}

fn to_number(v: Option<&JsonValue>) -> Option<f64> {
    let v = v?;
    if let Some(n) = v.as_f64() {
        if v.is_number() {
            return n.is_finite().then_some(n);
        }
    }
    if let Some(s) = v.as_str() {
        let t = s.trim();
        // /^-?\d+(?:\.\d+)?$/ asal
        let body = t.strip_prefix('-').unwrap_or(t);
        let (int_part, frac_part) = match body.split_once('.') {
            Some((a, b)) => (a, Some(b)),
            None => (body, None),
        };
        let int_ok = !int_part.is_empty() && int_part.chars().all(|c| c.is_ascii_digit());
        let frac_ok = frac_part.map_or(true, |f| !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()));
        if int_ok && frac_ok {
            return t.parse::<f64>().ok().filter(|n| n.is_finite());
        }
    }
    None
}

fn to_string(v: Option<&JsonValue>) -> Option<String> {
    let s = v?.as_str()?;
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn to_bool(v: Option<&JsonValue>) -> Option<bool> {
    match v {
        Some(JsonValue::Bool(b)) => Some(*b),
        Some(JsonValue::String(s)) if s == "true" => Some(true),
        Some(JsonValue::String(s)) if s == "false" => Some(false),
        _ => None,
    }
}

fn try_parse(value: &JsonValue) -> Option<JsonValue> {
    let s = value.as_str()?;
    let s = s.trim();
    if s.is_empty() || !(s.starts_with('{') || s.starts_with('[')) {
        return None;
    }
    let parsed: JsonValue = serde_json::from_str(s).ok()?;
    (parsed.is_object() || parsed.is_array()).then_some(parsed)
}

/// Breadth-first walk over nested objects and JSON-encoded string fields.
/// Returns every plain object reachable from the root.
fn walk_objects(root: &JsonValue) -> Vec<JsonValue> {
    let mut out: Vec<JsonValue> = Vec::new();
    let mut seen_strings: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<JsonValue> = VecDeque::new();
    queue.push_back(root.clone());
    while let Some(node) = queue.pop_front() {
        if is_plain_object(&node) {
            out.push(node.clone());
            for key in NESTED_KEYS {
                let Some(v) = node.get(*key) else { continue };
                if is_plain_object(v) || v.is_array() {
                    queue.push_back(v.clone());
                } else if let Some(s) = v.as_str() {
                    if seen_strings.insert(s.to_string()) {
                        if let Some(parsed) = try_parse(v) {
                            queue.push_back(parsed);
                        }
                    }
                }
            }
        } else if let Some(arr) = node.as_array() {
            for item in arr {
                if is_plain_object(item) || item.is_array() {
                    queue.push_back(item.clone());
                }
            }
        }
    }
    out
}

/// Descriptor hasil `parseQoderQueueInfo` asal (field `undefined` = None).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QoderQueueInfo {
    pub code: Option<String>,
    pub sub_code: Option<String>,
    pub is_queued: Option<bool>,
    pub model_key: Option<String>,
    pub queue_type: Option<String>,
    pub queue_count: Option<f64>,
    pub service_available: Option<bool>,
    pub retry_after_seconds: Option<f64>,
    pub wait_time: Option<f64>,
}

/**
 * Parse a queue payload into a normalised descriptor.
 *
 * Returns null unless the payload actually carries a queue signal — a plain
 * `code: "10605"` without the inner object still counts, because the code alone
 * is the signal the executor keys off.
 */
pub fn parse_qoder_queue_info(input: &JsonValue) -> Option<QoderQueueInfo> {
    let root = if input.is_string() {
        try_parse(input)?
    } else {
        input.clone()
    };
    let objects = walk_objects(&root);
    let mut info = QoderQueueInfo::default();
    for obj in &objects {
        if info.code.is_none() {
            info.code = to_string(obj.get("code"));
        }
        if info.sub_code.is_none() {
            info.sub_code = to_string(obj.get("subCode"));
        }
        if info.is_queued.is_none() {
            info.is_queued = to_bool(obj.get("isQueued"));
        }
        if info.model_key.is_none() {
            info.model_key = to_string(obj.get("modelKey"));
        }
        if info.queue_type.is_none() {
            info.queue_type = to_string(obj.get("queueType"));
        }
        if info.queue_count.is_none() {
            info.queue_count = to_number(obj.get("queueCount"));
        }
        if info.service_available.is_none() {
            info.service_available = to_bool(obj.get("serviceAvailable"));
        }
        if info.retry_after_seconds.is_none() {
            info.retry_after_seconds = to_number(obj.get("retryAfterSeconds"));
        }
        if info.wait_time.is_none() {
            info.wait_time = to_number(obj.get("waitTime"));
        }
    }

    let queued = info.is_queued == Some(true)
        || info.service_available == Some(false)
        || info.sub_code.as_deref() == Some("RESOURCE_LIMIT")
        || info.code.as_deref() == Some(QODER_QUEUE_CODE);

    queued.then_some(info)
}

/** Varian input string mentah (asal menerima `typeof input === "string"`). */
pub fn parse_qoder_queue_info_str(input: &str) -> Option<QoderQueueInfo> {
    parse_qoder_queue_info(&JsonValue::String(input.to_string()))
}

/**
 * True when a parsed response body carries the model-queue signal.
 * Accepts a raw string, a parsed object, or an SSE envelope body.
 */
pub fn is_qoder_queued_body(input: &JsonValue) -> bool {
    parse_qoder_queue_info(input).is_some()
}

/** Varian input string mentah dari `is_qoder_queued_body`. */
pub fn is_qoder_queued_body_str(input: &str) -> bool {
    parse_qoder_queue_info_str(input).is_some()
}

/**
 * Delay before the next attempt. (Dokumentasi trust asal dipertahankan:
 * hint refusal inference dihormati; hint status endpoint tidak dipercaya
 * di bawah STATUS_HINT_FLOOR_MS. Keduanya di-clamp MIN..MAX.)
 */
pub fn compute_qoder_queue_delay_ms(info: Option<&QoderQueueInfo>, from_status: bool) -> i64 {
    let hint = info
        .and_then(|i| i.retry_after_seconds.or(i.wait_time));
    let mut ms = hint.map_or(DEFAULT_RETRY_MS, |h| h * 1000.0);
    if from_status {
        ms = ms.max(STATUS_HINT_FLOOR_MS);
    }
    ms.clamp(MIN_RETRY_MS, MAX_RETRY_MS) as i64
}

/** Total budget for holding a request open while its model is queued. */
pub fn qoder_queue_max_wait_ms() -> f64 {
    match std::env::var(QODER_MODEL_QUEUE_MAX_WAIT_ENV) {
        Ok(raw) => match raw.trim().parse::<f64>() {
            Ok(n) if n.is_finite() && n > 0.0 => n,
            _ => DEFAULT_MAX_WAIT_MS,
        },
        Err(_) => DEFAULT_MAX_WAIT_MS,
    }
}

/// Parameter `qoderQueueStatusUrl` asal: `{requestSetId, modelKey, queueType}`.
#[derive(Debug, Clone, Default)]
pub struct QoderQueueStatusParams {
    pub request_set_id: Option<String>,
    pub model_key: Option<String>,
    pub queue_type: Option<String>,
}

/// Form-encoding `URLSearchParams.toString()` asal (application/x-www-form-urlencoded).
fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/**
 * The queue-status endpoint qodercli polls. Both parameters are required —
 * omitting either answers HTTP 400.
 * (`?` selalu ada di asal — `URLSearchParams` kosong pun menghasilkan trailing `?`.)
 */
pub fn qoder_queue_status_url(base_url: &str, params: &QoderQueueStatusParams) -> String {
    let mut pairs: Vec<String> = Vec::new();
    if let Some(v) = &params.request_set_id {
        if !v.is_empty() {
            pairs.push(format!("requestSetId={}", form_encode(v)));
        }
    }
    if let Some(v) = &params.model_key {
        if !v.is_empty() {
            pairs.push(format!("modelKey={}", form_encode(v)));
        }
    }
    if let Some(v) = &params.queue_type {
        if !v.is_empty() {
            pairs.push(format!("queueType={}", form_encode(v)));
        }
    }
    format!(
        "{base_url}/algo/api/v2/service/ask/queue/status?{}",
        pairs.join("&")
    )
}

/// Hasil `parseQoderQueueStatus` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct QoderQueueStatus {
    pub is_queued: bool,
    pub service_available: Option<bool>,
    pub model_key: Option<String>,
    pub queue_type: Option<String>,
    pub queue_count: Option<f64>,
    pub retry_after_seconds: Option<f64>,
    pub wait_time: Option<f64>,
}

/**
 * Parse the queue-status response. Returns null when the body is not the shape
 * we expect, which the caller treats as "status endpoint unusable" and falls
 * back to timed replays.
 */
pub fn parse_qoder_queue_status(input: &JsonValue) -> Option<QoderQueueStatus> {
    let root = if input.is_string() {
        try_parse(input)?
    } else {
        input.clone()
    };
    if !is_plain_object(&root) {
        return None;
    }
    let is_queued = to_bool(root.get("isQueued"))?;
    Some(QoderQueueStatus {
        is_queued,
        service_available: to_bool(root.get("serviceAvailable")),
        model_key: to_string(root.get("modelKey")),
        queue_type: to_string(root.get("queueType")),
        queue_count: to_number(root.get("queueCount")),
        retry_after_seconds: to_number(root.get("retryAfterSeconds")),
        wait_time: to_number(root.get("waitTime")),
    })
}

/** Varian input string mentah dari `parse_qoder_queue_status`. */
pub fn parse_qoder_queue_status_str(input: &str) -> Option<QoderQueueStatus> {
    parse_qoder_queue_status(&JsonValue::String(input.to_string()))
}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/queue.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn envelope() -> JsonValue {
        json!({
            "statusCodeValue": 200,
            "body": {
                "code": "10605",
                "message": "{\"isQueued\":true,\"modelKey\":\"auto\",\"queueCount\":0,\"queueType\":\"p3\",\"retryAfterSeconds\":30,\"serviceAvailable\":false,\"subCode\":\"RESOURCE_LIMIT\",\"waitTime\":30}",
                "subCode": "RESOURCE_LIMIT"
            }
        })
    }

    #[test]
    fn parses_nested_double_encoded_envelope() {
        let info = parse_qoder_queue_info(&envelope()).expect("queued");
        assert_eq!(info.code.as_deref(), Some("10605"));
        assert_eq!(info.model_key.as_deref(), Some("auto"));
        assert_eq!(info.queue_type.as_deref(), Some("p3"));
        assert_eq!(info.retry_after_seconds, Some(30.0));
        assert_eq!(info.sub_code.as_deref(), Some("RESOURCE_LIMIT"));
        assert!(is_qoder_queued_body(&envelope()));
    }

    #[test]
    fn code_only_counts_and_non_queue_is_null() {
        assert!(parse_qoder_queue_info(&json!({"code": "10605"})).is_some());
        assert!(parse_qoder_queue_info(&json!({"code": "1000", "message": "ok"})).is_none());
        assert!(parse_qoder_queue_info(&json!({"choices": []})).is_none());
        assert!(parse_qoder_queue_info_str("{\"code\":\"10605\"}").is_some());
        assert!(!is_qoder_queued_body_str("not json"));
    }

    #[test]
    fn delay_clamps_and_status_floor() {
        let info = QoderQueueInfo { retry_after_seconds: Some(2.0), ..Default::default() };
        assert_eq!(compute_qoder_queue_delay_ms(Some(&info), false), 15_000);
        assert_eq!(compute_qoder_queue_delay_ms(Some(&info), true), 30_000);
        let info = QoderQueueInfo { retry_after_seconds: Some(300.0), ..Default::default() };
        assert_eq!(compute_qoder_queue_delay_ms(Some(&info), false), 60_000);
        let info = QoderQueueInfo { wait_time: Some(20.0), ..Default::default() };
        assert_eq!(compute_qoder_queue_delay_ms(Some(&info), false), 20_000);
        assert_eq!(compute_qoder_queue_delay_ms(None, false), 30_000);
    }

    #[test]
    fn status_url_and_parse() {
        let p = QoderQueueStatusParams {
            request_set_id: Some("rs 1".into()),
            model_key: Some("auto".into()),
            queue_type: None,
        };
        assert_eq!(
            qoder_queue_status_url("https://api3.qoder.sh", &p),
            "https://api3.qoder.sh/algo/api/v2/service/ask/queue/status?requestSetId=rs+1&modelKey=auto"
        );
        assert!(qoder_queue_status_url("https://x", &QoderQueueStatusParams::default()).ends_with('?'));

        let st = parse_qoder_queue_status(&json!({
            "isQueued": true, "serviceAvailable": false, "modelKey": "auto",
            "queueType": "p3", "queueCount": 3, "retryAfterSeconds": 2, "waitTime": 30
        })).expect("status");
        assert!(st.is_queued);
        assert_eq!(st.queue_count, Some(3.0));
        assert!(parse_qoder_queue_status(&json!({"isQueued": "maybe"})).is_none());
        assert!(parse_qoder_queue_status(&json!([1, 2])).is_none());
        assert_eq!(qoder_queue_max_wait_ms(), 600_000.0);
    }
}
