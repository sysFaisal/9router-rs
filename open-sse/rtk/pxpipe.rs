//! port dari 9router `open-sse/rtk/pxpipe.js`.
//! PXPIPE: render bulky Claude-format context as dense PNGs via pxpipe-proxy's
//! library API (transformAnthropicMessages). Fail-open like every token saver:
//! any error/timeout returns { body: null, summary } and leaves the request untouched.
//!
//! Perbedaan yang dipaksa bahasa: `opts.transform` JS adalah fungsi async yang
//! diinjeksikan host; di Rust berupa closure async (future) yang sama
//! signature-nya dengan hasil transform pxpipe. Timeout diterapkan dengan
//! `tokio::time::timeout` (setara `Promise.race` asal) — CPU work yang kalah
//! balapan dibuang, body asal tidak pernah dimutasi.

#![allow(dead_code)]

use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;

const DEFAULT_TIMEOUT_MS: u64 = 15000;
const DEFAULT_MIN_CHARS: usize = 25000;
// pxpipe's own profitability gate assumes ~4 chars/token; reuse it for the
// estimated before/after numbers surfaced in stats (marked "estimated" in UI).
const EST_CHARS_PER_TOKEN: f64 = 4.0;

fn bodyChars(body: &Value) -> usize {
    serde_json::to_string(body).map(|s| s.len()).unwrap_or(0)
}

fn estTokens(chars: usize) -> i64 {
    (chars as f64 / EST_CHARS_PER_TOKEN).round() as i64
}

fn skipped(reason: &str, extra: Value) -> PxpipeOutcome {
    let mut summary = json!({"applied": false, "reason": reason});
    if let Value::Object(extra_obj) = extra {
        if let Value::Object(summary_obj) = &mut summary {
            for (k, v) in extra_obj {
                summary_obj.insert(k, v);
            }
        }
    }
    PxpipeOutcome { body: None, summary }
}

/// Hasil `compressWithPxpipe` asal: `{ body: Value|null, summary }`.
#[derive(Debug)]
pub struct PxpipeOutcome {
    pub body: Option<Value>,
    pub summary: Value,
}

/// Hasil transform pxpipe-proxy (padanan `result` asal:
/// `{ applied, reason?, detail?, body?, info?, cache? }`).
#[derive(Debug, Default)]
pub struct PxpipeTransformResult {
    pub applied: bool,
    pub reason: Option<String>,
    pub detail: Option<Value>,
    /// Byte body hasil transform (JSON Claude-format).
    pub body: Option<Vec<u8>>,
    pub info: Option<PxpipeInfo>,
    pub cache_owns_control: bool,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PxpipeInfo {
    pub compressed_chars: usize,
    pub image_count: usize,
    pub image_bytes: usize,
    pub image_tokens: Option<i64>,
    pub image_pixels: Option<i64>,
    pub baseline_tokens: Option<i64>,
}

/// Opsi `compressWithPxpipe` asal.
pub struct PxpipeOptions<F>
where
    F: Future<Output = Result<PxpipeTransformResult, String>> + Send,
{
    pub enabled: bool,
    pub format: String,
    pub model: String,
    pub min_chars: Option<usize>,
    pub timeout_ms: Option<u64>,
    pub transform: Option<Box<dyn FnOnce(Vec<u8>, String, usize) -> F + Send>>,
}

// Transform a Claude-format request body through pxpipe. Returns
// { body: <new body object> | null, summary } — body is null when nothing changed.
// opts.transform is injected by the host (src side) so open-sse stays free of
// filesystem/install concerns and remains usable standalone.
pub async fn compressWithPxpipe<F>(body: &Value, opts: PxpipeOptions<F>) -> PxpipeOutcome
where
    F: Future<Output = Result<PxpipeTransformResult, String>> + Send,
{
    if !opts.enabled {
        return skipped("disabled", json!({}));
    }
    let Some(transform) = opts.transform else {
        return skipped("not_installed", json!({}));
    };
    if body.is_null() {
        return skipped("missing_body", json!({}));
    }
    if opts.format != FORMATS::CLAUDE {
        return skipped("unsupported_format", json!({"detail": opts.format}));
    }

    let started_at = Instant::now();
    let original_chars = bodyChars(body);
    let threshold = opts.min_chars.filter(|&n| n > 0).unwrap_or(DEFAULT_MIN_CHARS);
    if original_chars < threshold {
        return skipped("below_threshold", json!({"originalChars": original_chars, "threshold": threshold}));
    }

    let encoded = match serde_json::to_vec(body) {
        Ok(v) => v,
        Err(e) => {
            return skipped(
                "transform_error",
                json!({"detail": e.to_string(), "originalChars": original_chars, "durationMs": started_at.elapsed().as_millis() as u64}),
            );
        }
    };
    let budget_ms = opts.timeout_ms.filter(|&n| n > 0).unwrap_or(DEFAULT_TIMEOUT_MS);

    // transformAnthropicMessages is local CPU work and can't be aborted; race a
    // timer and discard the result if it loses (input body is never mutated).
    let raced = tokio::time::timeout(Duration::from_millis(budget_ms), transform(encoded, opts.model, threshold)).await;
    let result = match raced {
        Err(_) => {
            return skipped("timeout", json!({"originalChars": original_chars, "durationMs": started_at.elapsed().as_millis() as u64}));
        }
        Ok(Err(e)) => {
            return skipped(
                "transform_error",
                json!({"detail": e, "originalChars": original_chars, "durationMs": started_at.elapsed().as_millis() as u64}),
            );
        }
        Ok(Ok(r)) => r,
    };

    if !result.applied {
        return skipped(
            result.reason.as_deref().unwrap_or("passthrough"),
            json!({
                "detail": result.detail,
                "originalChars": original_chars,
                "durationMs": started_at.elapsed().as_millis() as u64,
            }),
        );
    }

    let new_body: Value = match result.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()) {
        Some(v) => v,
        None => {
            return skipped("passthrough", json!({"originalChars": original_chars, "durationMs": started_at.elapsed().as_millis() as u64}));
        }
    };
    let compressed_body_chars = bodyChars(&new_body);
    let info = result.info.unwrap_or_default();
    let imaged_chars = info.compressed_chars;
    // The transformed body is BIGGER in bytes (base64 PNGs) but cheaper in tokens:
    // images bill by pixels (Anthropic: pixels/750), not by encoded length. So the
    // after-estimate is remaining-text tokens + image tokens — never chars/4 of the
    // new body. Provider-billed usage recorded per request stays the ground truth.
    let image_tokens_est: i64 = info.image_tokens.unwrap_or_else(|| {
        if let Some(pixels) = info.image_pixels {
            (pixels as f64 / 750.0).round() as i64
        } else {
            info.image_count as i64 * 4761
        }
    });
    let tokens_before_est: i64 = info.baseline_tokens.unwrap_or_else(|| estTokens(original_chars));
    let tokens_after_est: i64 = estTokens(original_chars.saturating_sub(imaged_chars)) + image_tokens_est;
    let mut summary = json!({
        "applied": true,
        "reason": "applied",
        "originalChars": original_chars,
        "compressedBodyChars": compressed_body_chars,
        "imagedChars": imaged_chars,
        "imageCount": info.image_count,
        "imageBytes": info.image_bytes,
        "tokensBeforeEst": tokens_before_est,
        "tokensAfterEst": tokens_after_est,
        "durationMs": started_at.elapsed().as_millis() as u64,
        "cacheOwnsControl": result.cache_owns_control,
    });
    let tokens_saved_est = (tokens_before_est - tokens_after_est).max(0);
    let saved_pct = if tokens_before_est > 0 {
        (tokens_saved_est as f64 / tokens_before_est as f64 * 10000.0).round() / 100.0
    } else {
        0.0
    };
    if let Value::Object(obj) = &mut summary {
        obj.insert("tokensSavedEst".to_string(), json!(tokens_saved_est));
        obj.insert("savedPct".to_string(), json!(saved_pct));
    }
    PxpipeOutcome { body: Some(new_body), summary }
}

pub fn formatPxpipeLog(summary: &Value) -> Option<String> {
    if summary.is_null() {
        return None;
    }
    if summary.get("applied").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let get = |k: &str| summary.get(k).cloned().unwrap_or(Value::Null);
    let fmt_num = |v: &Value| match v {
        Value::Number(n) => n.to_string(),
        _ => "0".to_string(),
    };
    Some(format!(
        "imaged {}ch → {} image(s) | est {}→{} tokens (-{}%) | {}ms",
        fmt_num(&get("imagedChars")),
        fmt_num(&get("imageCount")),
        fmt_num(&get("tokensBeforeEst")),
        fmt_num(&get("tokensAfterEst")),
        fmt_num(&get("savedPct")),
        fmt_num(&get("durationMs")),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    fn opts<F>(transform: Option<Box<dyn FnOnce(Vec<u8>, String, usize) -> F + Send>>) -> PxpipeOptions<F>
    where
        F: Future<Output = Result<PxpipeTransformResult, String>> + Send,
    {
        PxpipeOptions {
            enabled: true,
            format: "claude".to_string(),
            model: "claude-sonnet".to_string(),
            min_chars: None,
            timeout_ms: None,
            transform,
        }
    }

    #[tokio::test]
    async fn disabled_and_not_installed_skip() {
        let body = json!({"messages": []});
        let out = compressWithPxpipe(&body, PxpipeOptions { enabled: false, ..opts::<std::future::Ready<Result<PxpipeTransformResult, String>>>(None) }).await;
        assert_eq!(out.summary["reason"], "disabled");
        assert!(out.body.is_none());

        let out = compressWithPxpipe(&body, opts::<std::future::Ready<Result<PxpipeTransformResult, String>>>(None)).await;
        assert_eq!(out.summary["reason"], "not_installed");
    }

    #[tokio::test]
    async fn below_threshold_skips_without_transform() {
        let body = json!({"messages": [{"role": "user", "content": "hi"}]});
        let out = compressWithPxpipe(
            &body,
            opts(Some(Box::new(|_, _, _| std::future::ready(Ok(PxpipeTransformResult::default()))))),
        )
        .await;
        assert_eq!(out.summary["reason"], "below_threshold");
        assert!(out.body.is_none());
    }

    #[tokio::test]
    async fn unsupported_format_skips() {
        let body = json!({"messages": []});
        let mut o = opts(Some(Box::new(|_, _, _| std::future::ready(Ok(PxpipeTransformResult::default())))));
        o.format = "openai".to_string();
        let out = compressWithPxpipe(&body, o).await;
        assert_eq!(out.summary["reason"], "unsupported_format");
        assert_eq!(out.summary["detail"], "openai");
    }

    #[tokio::test]
    async fn applied_transform_builds_summary() {
        let big = "x".repeat(30_000);
        let body = json!({"messages": [{"role": "user", "content": big}]});
        let new_body = json!({"messages": [{"role": "user", "content": [{"type": "image"}]}]});
        let new_bytes = serde_json::to_vec(&new_body).unwrap();
        let out = compressWithPxpipe(
            &body,
            opts(Some(Box::new(move |_, _, _| {
                let nb = new_bytes.clone();
                std::future::ready(Ok(PxpipeTransformResult {
                    applied: true,
                    body: Some(nb),
                    info: Some(PxpipeInfo { compressed_chars: 25_000, image_count: 1, image_bytes: 9000, image_tokens: Some(1000), image_pixels: None, baseline_tokens: None }),
                    cache_owns_control: false,
                    ..Default::default()
                }))
            }))),
        )
        .await;
        assert_eq!(out.summary["applied"], true);
        assert!(out.body.is_some());
        assert_eq!(out.summary["imageCount"], 1);
        assert!(formatPxpipeLog(&out.summary).is_some());
    }

    #[test]
    fn format_log_none_when_not_applied() {
        assert!(formatPxpipeLog(&json!({"applied": false})).is_none());
        assert!(formatPxpipeLog(&Value::Null).is_none());
    }
}
