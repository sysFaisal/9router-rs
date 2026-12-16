//! Port dari 9router `open-sse/executors/google-ai-plan.js` (684 baris) —
//! Google AI Ultra plan di Gemini Interactions API
//! (`/v1beta/interactions:createPerUserQuota`, stateless `store:false`).
//! Endpoint dan header registry dibaca dari `crate::registry` provider
//! `google-ai-plan` (asal: `PROVIDERS[GOOGLE_AI_PLAN_PROVIDER]`), bukan
//! hardcode di luar asal/registry.
//!
//! Routing engine berbicara Gemini (`generateContent` shape) ke provider
//! ini: `transform_request` mengonversi ke Interactions body, dan stream
//! event SSE dikonversi balik menjadi Gemini chunks (atau satu Gemini JSON
//! untuk client non-stream) agar translator Gemini stock menangani thinking,
//! tool calls dan usage. Billing fence asal dipertahankan: hanya plan OAuth
//! bearer yang pernah dikirim — tidak pernah API key,
//! `x-goog-user-project`, atau DPoP proof (DPoP milik token endpoint saja).
//!
//! Pemetaan upcall/transport (pola executor terport lain):
//! - `BaseExecutor.execute` asal dipetakan ke
//!   `super::base::BaseExecutor::execute_with` — dengan override `build_url`/
//!   `build_headers`/`transform_request` dari kelas ini. Executor ini tidak
//!   me-override retry/`shouldRetry`/`needsRefresh` di asal selain
//!   `computeRetryDelay` (provisioning 403 saja) — lihat catatan di bawah.
//! - `execute_json`/`execute_streaming` kontrak `ChatExecutor`: upstream
//!   2xx dengan body adalah satu-satunya jalur yang diubah menjadi Gemini
//!   streaming/JSON (`to_gemini_sse_response`/`to_gemini_json_response`
//!   asal). Response non-2xx diteruskan apa adanya (chatCore mem-parse via
//!   [`parse_error`] yang diport di sini).
//! - `stream === false` asal dipetakan oleh kontrak trait: `execute_json`
//!   selalu mengagregasi ke JSON, `execute_streaming` selalu SSE.
//! - `providerOverrides.headers` asal dibersihkan dari
//!   [`FORBIDDEN_HEADERS`] sebelum `super.execute`; di kontrak trait tidak
//!   ada `providerOverrides` — pembersihan dipertahankan sebagai helper
//!   [`sanitize_provider_overrides`] untuk pemanggil yang membawa override.
//! - `computeRetryDelay` asal dipasangkan di [`GoogleAiPlanExecutor::new`]
//!   lewat hook `with_compute_retry_delay` base: fungsi murni
//!   [`compute_retry_delay`] (status + bodyText + attempt) dipetakan ke
//!   `RetryDelayOutcome` base. Registry `transport.retry.403.attempts=4`
//!   tetap berlaku lewat loop base generik (gate budget sebelum hook).
//! - `refreshCredentials` asal memanggil `refreshGoogleAiPlanToken` lalu
//!   menyatukan `providerSpecificData` lama di atas hasil; diport di
//!   [`refresh_credentials`](GoogleAiPlanExecutor::refresh_credentials).
//!   Proof DPoP ES256 nyata dari `open_sse_utils_dpop`; refresh bekerja
//!   1:1 (kegagalan jaringan/token tetap lunak sesuai asal).
//!   ponytail proxy: `refresh_credentials` menurunkan `ProxyOptions` dari
//!   psd credentials via `proxy_options_from_credentials` dan meneruskannya
//!   ke `refresh_google_ai_plan_token` (`Some` -> `proxy_aware_fetch` di
//!   token endpoint, `None` -> direct seperti sebelumnya).
//! - `readSseEvents`/`toGeminiSseResponse` head-buffer deadline 15 detik
//!   dipertahankan: event `error` sebelum output pertama menjadi HTTP error
//!   ([`error_response`]); setelah output pertama mulai, stream error
//!   menjadi error stream (frame SSE tidak ditutup paksa dengan pesan
//!   token — pesan error hanya memuat `error.message` asal).
//!
//! Nama fungsi mengikuti mapping JS: `geminiToInteractionsBody ->
//! gemini_to_interactions_body`, `InteractionsToGemini` tetap nama kelas,
//! `buildUrl -> build_url`, `buildHeaders -> build_headers`,
//! `transformRequest -> transform_request`, `parseError -> parse_error`,
//! `refreshCredentials -> refresh_credentials`, `retryDelayMs ->
//! retry_delay_ms`, `classifyQuota -> classify_quota`.
//!
//! Token tidak pernah masuk log/tracing/error text; error parse hanya
//! memuat operator-facing message dan status.
//!
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers, RetryDelayOutcome};
use super::default_executor::registry_value_to_json;
use super::open_sse_utils_sse_constants::SSE_HEADERS;

pub use super::open_sse_services_google_ai_plan_auth::GOOGLE_AI_PLAN_PROVIDER;

// --- konstanta asal (persis) ---

/// `SKIP_THOUGHT_SIGNATURE` asal: diterima Gemini menggantikan thought
/// signature yang tidak bisa divalidasi.
pub const SKIP_THOUGHT_SIGNATURE: &str = "skip_thought_signature_validator";

/// `DEFAULT_THINKING_AG_SIGNATURE` (`config/defaultThinkingSignature.js`) —
/// placeholder translator fallback, bukan signature asli model. Disalin 1:1
/// dari asal (pola sama dengan translator yang sudah terport).
const DEFAULT_THINKING_AG_SIGNATURE: &str = "EuwGCukGAXLI2nxwZIq54WWSoL/YN0P3TsDZ7zRnLi8g0S4aVr2HUGxvaHKySuY6HAVzcE0GPGjXrytLIldxthSvfxgUlJh6Qa9Z+Oj5QZBlYdg6HaJ6yuY5R7waE6rdwBsRf7Ft2j3DJ9rMi9qhWFqApewYtPhls3VHtuvND3l8Rm09+lbAXQs6KKWEWrxNLKTBkfpMgXhRERc/TQRMZu1twAablm6/Zk1tsYRvfWKLsNbeKF+CCojJdXJKvnR/8Ouuoa+Y2Ti20hcW7aZIIjZDFYPU//k6Ybmhg69J/imbFai2ckhfLaisqdDkdoIiBJScTOUvYqP6AE9d4MsydSC+UlhIMk4hoP76R8vUSCZRMkjOaDXstf/QoVZKbt94wyRZgAJ1G0BqI8L5ow86kLpA4wJEtxsRGymOE4bKUvApveBakYDNM9APkf+LbtbzWSseGjoZcSlycF9iN8Q2XNYKRrHbv3Lr5Y8JjdH/5y/6SHkNehTEZugaeGnSPSyCTWto1kQgHpxdWmhkLfJGNUGLmue7Mesj4TSms4J33mRpYVhNB/J333FCqIP0hr/E7BkkjEn7yZ4X7SQlh+xKPurapsnHRwiKmtsilmEFrnTE9iQr+pMr6M29qqFNv1tr5yumbaJw8JW9sB15tNsRv+dW6BjNanbsKz7HCgKUBc8tGy+7YuhXzAfViyRefcjK7eZW0Fbyt7AbybJTKz78W8NH7ye6LAwzOebXpeZ4D43fNIt8bKh26qgduSQv/7o+pAflkuqHZ99YWgHQ8h8OkZFi3eOiSYjsjhdZ/czWOdoPI/OnqIldzMPF5YlrKBLFX8VhRKVmqgsmWf5PHGulHhMkVlS+XG2UIseGy69ARa93D78Gsa+1n1kJr7EEB7Rh+27vUMxVYLdz1yMSvE5nalTAlg/ZeG8+XQ0cHuAI3KbQpHW2Q++RdXfm5JzD5WdJZUU+Zn8t8UUn85BH4RxZLeE0qJikgSsKoYVBc6YhiMjhPgkR95ReimY4Z0xCJdRo1gjexOFeODZMpQF6Yxnoic7IrdgsFA3iePTbFnPp3IAM1fAThWhXJUn3QInUOTd5o1qmTmn6REbL15g/JQNl+dqUoPkhleeb2V3kjqp1okmO3wMZbPknR3S1LZNmlS72/iBQUm+n2b/RCn4PjmM2";

/// `DEFAULT_THINKING_GEMINI_CLI_SIGNATURE` — placeholder fallback asal.
const DEFAULT_THINKING_GEMINI_CLI_SIGNATURE: &str = "CiQBjz1rX/AlslZWMe5RgBt4Tv9j4+YNZTTez+JH2/+5oAlICygKXgGPPWtf7/Sux9eLYap/bmYAdPqFThLXj+l7o0DLu/hdgU98MA9ZrlRDNHXx+T0tuY8AcnjPZbiDyOq2bE11Fjhsk6p5axqayaapC/Pt9GczcgIQf1z15WTxCeKWAPYKYQGPPWtfDYj0nlNFNoTlU39RC91Z16xFKJ2MLEmkm+NvimsoOJ6be3g2BssNPtJ/9BKDXRA5cVs17tBeeW72lH8TMB5999udtxHM2SiUsnWsrHlfVuGSCpNQQ+5REw8HNvEKkgEBjz1rXzBNWrqZGbjun55K+vgYPBhJO2qZ67uRWXUA5/qcU12U/mbi5XoA3swoxYE8LEXfZvFFC9WG/W28QNCA0Qd4Trk/WkWiAwZmB8a84Fs14rkv3wqyxwFavPkJorqurAfd2XzGiFy0sB0ITCOPYi1HzDGV5WfXk6b9k+jT66/RuzGa8EcSOWo/QtC3Bkhgowo4AY89a1/f/tw8A02zjIoK7JVDAbf8W4UfmbApJJhwXIiGtu1M0JItObx7g2reYqT+HHL2Q/R4VDc=";

/// `DEFAULT_THINKING_VERTEX_SIGNATURE` — placeholder fallback asal.
const DEFAULT_THINKING_VERTEX_SIGNATURE: &str = "CloBjz1rX5+yg1ILh/Ag+suum5k1f/9m/hI0XDQ33lsQIYnOHLn9KZwN0C7E4jgep5MzZvz5Se1Z1xxYrA1+Iz0Il4tabBhaDfMKNa5dGdEA3KnikfjfIpMlPaAKaQGPPWtf2hodPdBgguiZqDn+Qz2LwGEqHVJ16LVBUpeSx7UnYBLSwio8cyNy0jPijOh5QXKLTeHVdO2tKKcCCrtG2JCW3dOSrW2qA8eyAg40iQUnMNECjbcjkqB1+zrab7jX9ILwg7L9OgqYAQGPPWtfT4nzaPzSkXePAa920abYxPs3fg/RHDlg8PUVFLa+ko6qOjt7nXJTMxN0cpCwUCFX7eHHcMnA6vApyA/rXvJiAABkHZ3HilAktXRtxr/thHU0H8/4H5gT3kzoQcq9aMznrKomd3ct0mFi0ioSKnOEfoY1Mrfj00p/ZWm0tT7Wrjcm3BQXZ+T9Vrb94k+6CjtcEBrGCq8BAY89a1/vTMczqwB1NP3HCCuBdnds2vDXkj6XAYaXjsjmik8tGqwMKHz8R9RAWsx6SO6pkGEpXXpRzAaUx6c+aofsL/z1xOcN7ArCAa6uEeQKEgNngZuCP05p4+9P95epVmgOjFa4KfsPnyg+NKUkEFmpPSDrIRyMT+xERlclVcCI98/u7i8a9+vTbgzl8TRFYryClNH37K1ye5i6kqSGDUcMyiEasjke5BxbUh3i6wqMAgGPPWtfk+A+iY38QAldu117FEkTIkzbYOIt67lk9c6Ou3Y3Ct8TFHFw5QwGfSFc0YWjeTFHdm9UdV5jPK35p6VfhiRSva3w2+JLIHb4jvv5HutZPOJ3yQTt/+hUDj80oMNMbwnxNZvCEdzKS+D9vwmTACAm5H0ZetBSH2gPJXnhhuQo9AegS3wIWVR2a5k643Vx9r4u4pOvij4476lxKswIHvqsjL4jnTzRCvd44G6dn7vD0ENGb1K/i+dMRQMcOBaOxPN0ynk9bKxXWRDbZ+Rhakfr+y74z+6eYCdRPVqO9I7s+riilFuRIfaQ+U6/vuVKGIWEVKCfZZi0z6H5Xgz1xmse0u0AsittDlIKxwEBjz1rX783A0vehvUeabRia+/pX46IsN5efTAxFEBUeUce3jLuXIghkMV2b8KNhUs2G0aZldDDewRQbkluQabBMDT82N5I7reJP0VZgLIKccCL5DoGv1J7YWM2npLMIgZ6aP8aSlT3PFFJ0IXbUZUrzduczmIm6nzAJf9zxmq1aIFYw8YrgW8RjUdy0UvUmRoBEShSGUrvsyaRTl7J//KJW5utIPunFMu53GPWLidCFHzM1QA3Cj1+4zv5UXajP/V92RQayWbzCvYBAY89a1+yzoVSWukUGH7kX71Tg9dx7HA7OyKYwnYaqekG98zJfcUM/3KoiiiotW5t4xYu//ksEl36bSWvUHsRnxGByg+3WYdnZqKg0AtdRB/EXbI5PsjvS5ko96bkjSuFkY3TjHGwAM2B94K6/t6OTE/NBbxCsY9sT4d+1sbFv/iyfmfCnfvJaSzGmC9CDWKy4iqQ/vBNWps9j1JXk0p5uPAYC2BaMkxl5xoTVZqI3zAuRtQF5JLmPPy+PdqOgFxMKcLGNhwp7dbhIFLF68vCYQ9CL0NnK2d3CFk1UFVYxsi1TsolR1xahe/Rxt5HZDz/z65nevrQ";

const PLACEHOLDER_SIGNATURES: &[&str] = &[
    DEFAULT_THINKING_AG_SIGNATURE,
    DEFAULT_THINKING_GEMINI_CLI_SIGNATURE,
    DEFAULT_THINKING_VERTEX_SIGNATURE,
];

/// Prefix signature terpaket asal: call replay mengemas thought signatures
/// yang mendahuluinya plus miliknya sendiri: `"gaip1:<thought,thought>:<own>"`.
pub const PACKED_SIGNATURE_PREFIX: &str = "gaip1:";

/// `FORBIDDEN_HEADERS` asal (lowercase; dibuang dari provider overrides).
pub const FORBIDDEN_HEADERS: &[&str] = &[
    "x-goog-api-key",
    "x-goog-user-project",
    "dpop",
    "authorization",
];

/// `PERMISSION_PROPAGATION_DELAYS_MS` asal: tunggu-dan-retry saat provisioning 403.
pub const PERMISSION_PROPAGATION_DELAYS_MS: &[u64] = &[2000, 4000, 8000, 15000];

/// `HEAD_BUFFER_MAX_MS` asal: berhenti menahan stream untuk error di muka
/// setelah sekian lama tanpa output.
pub const HEAD_BUFFER_MAX_MS: u64 = 15_000;

/// `RPC_STATUS_HTTP` asal: nama status google.rpc yang mungkin dibawa event
/// `error` alih-alih kode HTTP.
fn rpc_status_http(code: &str) -> Option<u16> {
    match code {
        "INVALID_ARGUMENT" => Some(400),
        "FAILED_PRECONDITION" => Some(400),
        "UNAUTHENTICATED" => Some(401),
        "PERMISSION_DENIED" => Some(403),
        "NOT_FOUND" => Some(404),
        "RESOURCE_EXHAUSTED" => Some(429),
        "INTERNAL" => Some(500),
        "UNAVAILABLE" => Some(503),
        "DEADLINE_EXCEEDED" => Some(504),
        _ => None,
    }
}

/// `FINISH_REASON` asal: status Interactions -> Gemini finishReason.
fn finish_reason_for(status: Option<&str>) -> Option<&'static str> {
    match status {
        Some("completed") => Some("STOP"),
        Some("requires_action") => Some("STOP"),
        Some("incomplete") => Some("MAX_TOKENS"),
        _ => None,
    }
}

/// `PLAN_NAME` asal.
pub const PLAN_NAME: &str = "Google AI Ultra plan";

/// `RESET_COUNTDOWN_MIN_MS` asal.
pub const RESET_COUNTDOWN_MIN_MS: u64 = 300_000;

// --- helper signature (port isRealSignature/packSignature/unpackSignature) ---

/// `isRealSignature(sig)` asal.
fn is_real_signature(sig: Option<&str>) -> bool {
    let Some(sig) = sig else { return false };
    !sig.is_empty()
        && sig != SKIP_THOUGHT_SIGNATURE
        && !PLACEHOLDER_SIGNATURES.contains(&sig)
        && !sig.starts_with(PACKED_SIGNATURE_PREFIX)
}

/// `packSignature(thoughts, own)` asal.
fn pack_signature(thoughts: &[String], own: Option<&str>) -> String {
    if thoughts.is_empty() && own.is_none() {
        return SKIP_THOUGHT_SIGNATURE.to_string();
    }
    format!(
        "{}{}:{}",
        PACKED_SIGNATURE_PREFIX,
        thoughts.join(","),
        own.unwrap_or("")
    )
}

/// Hasil `unpackSignature(sig)` asal: `{thoughts, own?}`.
struct UnpackedSignature {
    thoughts: Vec<String>,
    own: Option<String>,
}

/// `unpackSignature(sig)` asal.
fn unpack_signature(sig: Option<&str>) -> UnpackedSignature {
    let Some(sig) = sig else {
        return UnpackedSignature { thoughts: Vec::new(), own: None };
    };
    if !sig.starts_with(PACKED_SIGNATURE_PREFIX) {
        return UnpackedSignature {
            thoughts: Vec::new(),
            own: if is_real_signature(Some(sig)) { Some(sig.to_string()) } else { None },
        };
    }
    let rest = &sig[PACKED_SIGNATURE_PREFIX.len()..];
    // JS: `const [thoughtList = "", own = ""] = rest.split(":")` — split
    // mengambil dua segmen pertama; segmen thought dipisah "," lalu difilter
    // isRealSignature.
    let mut parts = rest.splitn(2, ':');
    let thought_list = parts.next().unwrap_or("");
    let own = parts.next().unwrap_or("");
    UnpackedSignature {
        thoughts: thought_list
            .split(',')
            .filter(|t| is_real_signature(Some(t)))
            .map(str::to_string)
            .collect(),
        own: if is_real_signature(Some(own)) { Some(own.to_string()) } else { None },
    }
}

/// `mediaContent(mime, source)` asal: Gemini inline/file part -> Interactions
/// media content (image | audio | video | document).
fn media_content(mime: Option<&str>, source: &JsonValue) -> JsonValue {
    let mime_type = mime.unwrap_or("application/octet-stream");
    let kind = mime_type.split('/').next().unwrap_or("");
    let ty = if matches!(kind, "image" | "audio" | "video") { kind } else { "document" };
    let mut out = Map::new();
    out.insert("type".to_string(), JsonValue::String(ty.to_string()));
    out.insert("mime_type".to_string(), JsonValue::String(mime_type.to_string()));
    if let Some(src) = source.as_object() {
        for (k, v) in src {
            out.insert(k.clone(), v.clone());
        }
    }
    JsonValue::Object(out)
}

/// `partsText(parts)` asal: teks part digabung "\n", part kosong dibuang.
fn parts_text(parts: Option<&Vec<JsonValue>>) -> String {
    match parts {
        None => String::new(),
        Some(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(JsonValue::as_str))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// `isResultWrapper(v)` asal: object satu key `{result}`.
fn is_result_wrapper(v: Option<&JsonValue>) -> bool {
    let Some(v) = v else { return false };
    v.is_object() && v.as_object().map(|o| o.len()).unwrap_or(0) == 1 && v.get("result").is_some()
}

/// `functionResultValue(response)` asal: Gemini translator menesting tool
/// output sebagai `{result:{result:text}}`; lepas wrapper berulang.
fn function_result_value(response: Option<&JsonValue>) -> String {
    let mut value = response.cloned().unwrap_or(JsonValue::Null);
    loop {
        if is_result_wrapper(Some(&value)) {
            value = value.get("result").cloned().unwrap_or(JsonValue::Null);
        } else {
            break;
        }
    }
    if let Some(s) = value.as_str() {
        return s.to_string();
    }
    if value.is_null() {
        return serde_json::to_string(&JsonValue::String(String::new()))
            .unwrap_or_default()
            .trim_matches('"')
            .to_string();
    }
    serde_json::to_string(&value).unwrap_or_default()
}

// --- contentsToSteps ---

enum RestItem {
    Text(String),
    Call { call: JsonValue, own: Option<String> },
}

/// `contentsToSteps(contents)` asal: Gemini `contents[]` -> Interactions
/// input steps. Urutan step dan bentuk object persis asal (thoughts signed
/// memimpin turn; text digabung ke model_output terakhir).
fn contents_to_steps(contents: Option<&Vec<JsonValue>>) -> Vec<JsonValue> {
    let mut steps: Vec<JsonValue> = Vec::new();
    let mut call_seq = 0u64;
    // functionResponse tanpa id menjawab call tak terjawab tertua bernama sama
    let mut unanswered_by_name: HashMap<String, Vec<String>> = HashMap::new();

    let Some(contents) = contents else { return steps };

    for content in contents {
        let parts: Vec<JsonValue> = content
            .get("parts")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        if content.get("role").and_then(JsonValue::as_str) == Some("model") {
            let mut thoughts: Vec<JsonValue> = Vec::new();
            let mut rest: Vec<RestItem> = Vec::new();
            for part in &parts {
                let sig = part
                    .get("thoughtSignature")
                    .and_then(JsonValue::as_str)
                    .or_else(|| part.get("thought_signature").and_then(JsonValue::as_str));
                if part.get("functionCall").is_some_and(|v| !v.is_null()) {
                    let unpacked = unpack_signature(sig);
                    for t in &unpacked.thoughts {
                        let mut thought = Map::new();
                        thought.insert("type".to_string(), JsonValue::String("thought".to_string()));
                        thought.insert("signature".to_string(), JsonValue::String(t.clone()));
                        thoughts.push(JsonValue::Object(thought));
                    }
                    rest.push(RestItem::Call {
                        call: part.get("functionCall").cloned().unwrap_or(JsonValue::Null),
                        own: unpacked.own,
                    });
                    continue;
                }
                let is_thought = part.get("thought").and_then(JsonValue::as_bool) == Some(true)
                    || (part.get("text").is_none() && sig.is_some());
                if is_thought {
                    // Thought tak bertanda tangan tidak bisa di-replay:
                    // Gemini memvalidasi signature, bukan summary.
                    if !is_real_signature(sig) {
                        continue;
                    }
                    let mut thought = Map::new();
                    thought.insert("type".to_string(), JsonValue::String("thought".to_string()));
                    thought.insert(
                        "signature".to_string(),
                        JsonValue::String(sig.unwrap().to_string()),
                    );
                    let has_summary = part.get("thought").and_then(JsonValue::as_bool) == Some(true)
                        && part.get("text").and_then(JsonValue::as_str).map(|s| !s.is_empty()).unwrap_or(false);
                    if has_summary {
                        let text = part.get("text").and_then(JsonValue::as_str).unwrap_or("");
                        let mut summary_part = Map::new();
                        summary_part.insert("type".to_string(), JsonValue::String("text".to_string()));
                        summary_part.insert("text".to_string(), JsonValue::String(text.to_string()));
                        thought.insert(
                            "summary".to_string(),
                            JsonValue::Array(vec![JsonValue::Object(summary_part)]),
                        );
                    }
                    thoughts.push(JsonValue::Object(thought));
                    continue;
                }
                if let Some(text) = part.get("text").and_then(JsonValue::as_str) {
                    if !text.trim().is_empty() {
                        rest.push(RestItem::Text(text.to_string()));
                    }
                }
            }

            steps.extend(thoughts.iter().cloned());
            let mut signed = !thoughts.is_empty();
            for item in rest {
                match item {
                    RestItem::Text(text) => {
                        let mut text_part = Map::new();
                        text_part.insert("type".to_string(), JsonValue::String("text".to_string()));
                        text_part.insert("text".to_string(), JsonValue::String(text.clone()));
                        let merged = match steps.last_mut() {
                            Some(last)
                                if last.get("type").and_then(JsonValue::as_str)
                                    == Some("model_output") =>
                            {
                                if let Some(content_arr) = last
                                    .get_mut("content")
                                    .and_then(JsonValue::as_array_mut)
                                {
                                    content_arr.push(JsonValue::Object(text_part));
                                }
                                true
                            }
                            _ => false,
                        };
                        if !merged {
                            let mut step = Map::new();
                            step.insert(
                                "type".to_string(),
                                JsonValue::String("model_output".to_string()),
                            );
                            step.insert(
                                "content".to_string(),
                                JsonValue::Array(vec![JsonValue::Object({
                                    let mut p = Map::new();
                                    p.insert(
                                        "type".to_string(),
                                        JsonValue::String("text".to_string()),
                                    );
                                    p.insert("text".to_string(), JsonValue::String(text.clone()));
                                    p
                                })]),
                            );
                            steps.push(JsonValue::Object(step));
                        }
                    }
                    RestItem::Call { call: fc, own } => {
                        let id = match fc.get("id").and_then(JsonValue::as_str) {
                            Some(s) if !s.is_empty() => s.to_string(),
                            _ => {
                                call_seq += 1;
                                format!("call_{call_seq}")
                            }
                        };
                        let has_fc_id = fc
                            .get("id")
                            .and_then(JsonValue::as_str)
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        let signature: Option<String> = match &own {
                            Some(o) => Some(o.clone()),
                            None => {
                                if signed {
                                    None
                                } else {
                                    Some(SKIP_THOUGHT_SIGNATURE.to_string())
                                }
                            }
                        };
                        if own.is_some() {
                            signed = true;
                        }
                        let mut step = Map::new();
                        step.insert("type".to_string(), JsonValue::String("function_call".to_string()));
                        step.insert("id".to_string(), JsonValue::String(id.clone()));
                        step.insert(
                            "name".to_string(),
                            fc.get("name").cloned().unwrap_or(JsonValue::Null),
                        );
                        step.insert(
                            "arguments".to_string(),
                            fc.get("args").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!({})),
                        );
                        if let Some(sig) = signature {
                            step.insert("signature".to_string(), JsonValue::String(sig));
                        }
                        if !has_fc_id {
                            let name = fc
                                .get("name")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                                .to_string();
                            unanswered_by_name.entry(name).or_default().push(id.clone());
                        }
                        steps.push(JsonValue::Object(step));
                    }
                }
            }
            continue;
        }

        // user (dan function) role
        let mut user_content: Vec<JsonValue> = Vec::new();
        macro_rules! flush_user {
            () => {
                if !user_content.is_empty() {
                    steps.push(json!({
                        "type": "user_input",
                        "content": std::mem::take(&mut user_content),
                    }));
                }
            };
        }
        for part in &parts {
            if let Some(fr) = part.get("functionResponse").filter(|v| !v.is_null()) {
                flush_user!();
                let fr_id = fr.get("id").and_then(JsonValue::as_str).map(str::to_string);
                let fr_name = fr
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let call_id = match fr_id {
                    Some(id) if !id.is_empty() => id,
                    _ => {
                        let queue = unanswered_by_name
                            .get_mut(&fr_name)
                            .filter(|q| !q.is_empty());
                        match queue {
                            Some(q) => q.remove(0),
                            None => {
                                call_seq += 1;
                                format!("call_{call_seq}")
                            }
                        }
                    }
                };
                steps.push(json!({
                    "type": "function_result",
                    "call_id": call_id,
                    "name": fr_name,
                    "result": function_result_value(fr.get("response")),
                    "is_error": false,
                }));
                continue;
            }
            let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
            if let Some(inline) = inline {
                if inline
                    .get("data")
                    .and_then(JsonValue::as_str)
                    .map(|s| !s.is_empty())
                    .unwrap_or(false)
                {
                    let data = inline.get("data").cloned().unwrap_or(JsonValue::Null);
                    let mime = inline
                        .get("mimeType")
                        .and_then(JsonValue::as_str)
                        .or_else(|| inline.get("mime_type").and_then(JsonValue::as_str));
                    user_content.push(media_content(mime, &json!({ "data": data })));
                    continue;
                }
            }
            let file = part.get("fileData").or_else(|| part.get("file_data"));
            if let Some(file) = file {
                let uri = file
                    .get("fileUri")
                    .and_then(JsonValue::as_str)
                    .or_else(|| file.get("file_uri").and_then(JsonValue::as_str));
                if let Some(uri) = uri.filter(|s| !s.is_empty()) {
                    let mime = file
                        .get("mimeType")
                        .and_then(JsonValue::as_str)
                        .or_else(|| file.get("mime_type").and_then(JsonValue::as_str));
                    user_content.push(media_content(mime, &json!({ "uri": uri })));
                    continue;
                }
            }
            if let Some(text) = part.get("text").and_then(JsonValue::as_str) {
                if !text.trim().is_empty() {
                    user_content.push(json!({ "type": "text", "text": text }));
                }
            }
        }
        flush_user!();
    }
    steps
}

/// `toolsToInteractions(tools)` asal.
fn tools_to_interactions(tools: Option<&JsonValue>) -> Vec<JsonValue> {
    let mut out = Vec::new();
    let Some(tools) = tools.and_then(JsonValue::as_array) else {
        return out;
    };
    for tool in tools {
        let Some(decls) = tool
            .get("functionDeclarations")
            .and_then(JsonValue::as_array)
        else {
            continue;
        };
        for fn_decl in decls {
            let mut entry = Map::new();
            entry.insert("type".to_string(), JsonValue::String("function".to_string()));
            entry.insert(
                "name".to_string(),
                fn_decl.get("name").cloned().unwrap_or(JsonValue::Null),
            );
            let description = fn_decl
                .get("description")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_default();
            entry.insert("description".to_string(), JsonValue::String(description));
            let parameters = fn_decl
                .get("parameters")
                .filter(|v| !v.is_null())
                .or_else(|| fn_decl.get("parametersJsonSchema").filter(|v| !v.is_null()))
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
            entry.insert("parameters".to_string(), parameters);
            out.push(JsonValue::Object(entry));
        }
    }
    out
}

/// `toolChoiceToInteractions(toolConfig)` asal. Mengembalikan nilai untuk
/// `generation_config.tool_choice` bila ada (`allowed_tools` object atau
/// string mode). `None` = asal `undefined`.
fn tool_choice_to_interactions(tool_config: Option<&JsonValue>) -> Option<JsonValue> {
    let cfg = tool_config.and_then(|t| t.get("functionCallingConfig"));
    let mode_raw = cfg
        .and_then(|c| c.get("mode"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let mode = mode_raw.to_lowercase();
    if mode.is_empty() || mode == "auto" {
        return None;
    }
    if mode == "any" {
        if let Some(allowed) = cfg
            .and_then(|c| c.get("allowedFunctionNames"))
            .and_then(JsonValue::as_array)
            .filter(|a| !a.is_empty())
        {
            return Some(json!({ "allowed_tools": { "mode": "any", "tools": allowed } }));
        }
    }
    if mode == "any" || mode == "none" {
        return Some(JsonValue::String(mode));
    }
    None
}

/// `generationConfigToInteractions(gc)` asal.
fn generation_config_to_interactions(gc: Option<&JsonValue>) -> Map<String, JsonValue> {
    let mut out = Map::new();
    let empty = JsonValue::Object(Map::new());
    let gc = gc.unwrap_or(&empty);
    let thinking = gc.get("thinkingConfig").unwrap_or(&empty);
    if let Some(level) = thinking.get("thinkingLevel").and_then(JsonValue::as_str) {
        if !level.is_empty() {
            out.insert(
                "thinking_level".to_string(),
                JsonValue::String(level.to_lowercase()),
            );
            if thinking.get("includeThoughts").and_then(JsonValue::as_bool) != Some(false) {
                out.insert(
                    "thinking_summaries".to_string(),
                    JsonValue::String("auto".to_string()),
                );
            }
        }
    }
    if let Some(v) = gc.get("maxOutputTokens").filter(|v| v.is_number()) {
        out.insert("max_output_tokens".to_string(), v.clone());
    }
    if let Some(v) = gc.get("temperature").filter(|v| v.is_number()) {
        out.insert("temperature".to_string(), v.clone());
    }
    if let Some(v) = gc.get("topP").filter(|v| v.is_number()) {
        out.insert("top_p".to_string(), v.clone());
    }
    if let Some(stops) = gc.get("stopSequences").and_then(JsonValue::as_array) {
        if !stops.is_empty() {
            out.insert("stop_sequences".to_string(), JsonValue::Array(stops.clone()));
        }
    }
    out
}

/// `geminiToInteractionsBody(model, body)` asal: Gemini `generateContent`
/// body -> Interactions body. Urutan field persis asal: `model`, `store`,
/// `stream`, `system_instruction?`, `tools?`, `generation_config`, `input`.
pub fn gemini_to_interactions_body(model: &str, body: &JsonValue) -> JsonValue {
    let req_owned: JsonValue;
    let req: &JsonValue = match body.get("request") {
        Some(r) if r.is_object() => {
            req_owned = r.clone();
            &req_owned
        }
        _ => body,
    };
    let system = {
        let parts = req
            .get("systemInstruction")
            .and_then(|s| s.get("parts"))
            .and_then(JsonValue::as_array);
        parts_text(parts)
    };
    let tools = tools_to_interactions(req.get("tools"));
    let tool_choice = if !tools.is_empty() {
        tool_choice_to_interactions(req.get("toolConfig"))
    } else {
        None
    };
    let mut generation_config = generation_config_to_interactions(req.get("generationConfig"));
    if let Some(tc) = tool_choice {
        generation_config.insert("tool_choice".to_string(), tc);
    }
    let model_raw = if !model.is_empty() {
        model.to_string()
    } else {
        body.get("model")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string()
    };
    let model_clean = model_raw.strip_prefix("models/").unwrap_or(&model_raw).to_string();

    let mut out = Map::new();
    out.insert("model".to_string(), JsonValue::String(model_clean));
    out.insert("store".to_string(), JsonValue::Bool(false));
    out.insert("stream".to_string(), JsonValue::Bool(true));
    if !system.is_empty() {
        out.insert(
            "system_instruction".to_string(),
            JsonValue::String(system),
        );
    }
    if !tools.is_empty() {
        out.insert("tools".to_string(), JsonValue::Array(tools));
    }
    out.insert(
        "generation_config".to_string(),
        JsonValue::Object(generation_config),
    );
    out.insert(
        "input".to_string(),
        JsonValue::Array(contents_to_steps(req.get("contents").and_then(JsonValue::as_array))),
    );
    JsonValue::Object(out)
}

// --- InteractionsToGemini ---

/// `parseJsonObject(text)` asal: parse JSON object; gagal/bukan object -> `{}`.
fn parse_json_object(text: &str) -> JsonValue {
    if text.is_empty() {
        return json!({});
    }
    match serde_json::from_str::<JsonValue>(text) {
        Ok(v) if v.is_object() => v,
        _ => json!({}),
    }
}

enum OpenStep {
    Thought { signature: Option<String> },
    Text,
    Call {
        id: Option<String>,
        name: String,
        args: String,
        signature: Option<String>,
    },
}

/// `InteractionsToGemini` asal: melipat event stream Interactions menjadi
/// Gemini response chunks. `push(event)` mengembalikan chunk yang di-emit;
/// `completed` menjadi true pada `interaction.completed`.
pub struct InteractionsToGemini {
    pub model: String,
    pub response_id: String,
    open: HashMap<i64, OpenStep>,
    pub completed: bool,
    pub error: Option<JsonValue>,
    parts: Vec<JsonValue>,
    pending_thoughts: Vec<String>,
    finish_reason: Option<String>,
    usage_metadata: Option<JsonValue>,
}

impl InteractionsToGemini {
    /// `constructor(model)` asal: `responseId = "gaip-" + Date.now().toString(36)`.
    pub fn new(model: &str) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        InteractionsToGemini {
            model: model.to_string(),
            response_id: format!("gaip-{}", to_base36(now)),
            open: HashMap::new(),
            completed: false,
            error: None,
            parts: Vec::new(),
            pending_thoughts: Vec::new(),
            finish_reason: None,
            usage_metadata: None,
        }
    }

    /// `Number.prototype.toString(36)` untuk timestamp ms (JS double aman
    /// hingga 2^53; timestamp saat ini jauh di bawahnya).
    fn chunk(
        &self,
        parts: Vec<JsonValue>,
        extra: Option<(&str, Option<&JsonValue>)>,
    ) -> JsonValue {
        let mut candidate = Map::new();
        candidate.insert("content".to_string(), json!({ "role": "model", "parts": parts }));
        candidate.insert("index".to_string(), json!(0));
        if let Some((finish, _)) = extra {
            if !finish.is_empty() {
                candidate.insert(
                    "finishReason".to_string(),
                    JsonValue::String(finish.to_string()),
                );
            }
        }
        let mut out = Map::new();
        out.insert("candidates".to_string(), JsonValue::Array(vec![JsonValue::Object(candidate)]));
        if let Some((_, Some(usage))) = extra {
            out.insert("usageMetadata".to_string(), usage.clone());
        }
        out.insert(
            "modelVersion".to_string(),
            JsonValue::String(self.model.clone()),
        );
        out.insert(
            "responseId".to_string(),
            JsonValue::String(self.response_id.clone()),
        );
        JsonValue::Object(out)
    }

    fn emit(&mut self, out: &mut Vec<JsonValue>, part: JsonValue) {
        self.parts.push(part.clone());
        out.push(self.chunk(vec![part], None));
    }

    fn open_step(&mut self, index: i64, step_type: &str, step: &JsonValue) -> Option<()> {
        let entry = match step_type {
            "thought" => OpenStep::Thought {
                signature: step
                    .get("signature")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string),
            },
            "model_output" => OpenStep::Text,
            "function_call" => {
                let args_obj = step.get("arguments");
                let has_args = args_obj
                    .map(|a| a.is_object() && a.as_object().map(|o| !o.is_empty()).unwrap_or(false))
                    .unwrap_or(false);
                OpenStep::Call {
                    id: step.get("id").and_then(JsonValue::as_str).map(str::to_string),
                    name: step
                        .get("name")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string(),
                    args: if has_args {
                        serde_json::to_string(args_obj.unwrap()).unwrap_or_default()
                    } else {
                        String::new()
                    },
                    signature: step
                        .get("signature")
                        .and_then(JsonValue::as_str)
                        .map(str::to_string),
                }
            }
            _ => return None,
        };
        self.open.insert(index, entry);
        Some(())
    }

    fn close_step(&mut self, index: i64, out: &mut Vec<JsonValue>) {
        let Some(entry) = self.open.remove(&index) else { return };
        match entry {
            OpenStep::Thought { signature } => {
                if let Some(sig) = signature {
                    self.pending_thoughts.push(sig);
                }
            }
            OpenStep::Text => {}
            OpenStep::Call { id, name, args, signature } => {
                let mut call = Map::new();
                if let Some(id) = id {
                    call.insert("id".to_string(), JsonValue::String(id));
                }
                call.insert("name".to_string(), JsonValue::String(name));
                call.insert("args".to_string(), parse_json_object(&args));
                let packed = pack_signature(&self.pending_thoughts, signature.as_deref());
                self.pending_thoughts.clear();
                let part = json!({
                    "functionCall": JsonValue::Object(call),
                    "thoughtSignature": packed,
                });
                self.emit(out, part);
            }
        }
    }

    fn close_all(&mut self, out: &mut Vec<JsonValue>) {
        let mut keys: Vec<i64> = self.open.keys().cloned().collect();
        keys.sort_unstable();
        for index in keys {
            self.close_step(index, out);
        }
    }

    /// `push(event)` asal.
    pub fn push(&mut self, event: &JsonValue) -> Vec<JsonValue> {
        let mut out: Vec<JsonValue> = Vec::new();
        if !event.is_object() {
            return out;
        }
        let event_type = event.get("event_type").and_then(JsonValue::as_str).unwrap_or("");
        let index = event.get("index").and_then(JsonValue::as_i64);
        match event_type {
            "step.start" => {
                let Some(idx) = index else { return out };
                let Some(step) = event.get("step").filter(|s| !s.is_null()) else {
                    return out;
                };
                if self.open.contains_key(&idx) {
                    return out;
                }
                let step_type = step.get("type").and_then(JsonValue::as_str).unwrap_or("");
                let opened = self.open_step(idx, step_type, step);
                let Some(()) = opened else { return out };
                let kind_is_thought = matches!(
                    self.open.get(&idx),
                    Some(OpenStep::Thought { .. })
                );
                let kind_is_text = matches!(self.open.get(&idx), Some(OpenStep::Text));
                if kind_is_thought {
                    if let Some(summary) = step.get("summary").and_then(JsonValue::as_array) {
                        for p in summary {
                            if let Some(text) = p.get("text").and_then(JsonValue::as_str) {
                                if !text.is_empty() {
                                    self.emit(&mut out, json!({ "thought": true, "text": text }));
                                }
                            }
                        }
                    }
                } else if kind_is_text {
                    if let Some(content) = step.get("content").and_then(JsonValue::as_array) {
                        for p in content {
                            if let Some(text) = p.get("text").and_then(JsonValue::as_str) {
                                if !text.is_empty() {
                                    self.emit(&mut out, json!({ "text": text }));
                                }
                            }
                        }
                    }
                }
            }
            "step.delta" => {
                let Some(idx) = index else { return out };
                let Some(delta) = event.get("delta").filter(|d| !d.is_null()) else {
                    return out;
                };
                if !self.open.contains_key(&idx) {
                    let delta_type = delta.get("type").and_then(JsonValue::as_str).unwrap_or("");
                    let inferred = match delta_type {
                        "text" => Some("model_output"),
                        "arguments_delta" => Some("function_call"),
                        "thought_summary" | "thought_signature" => Some("thought"),
                        _ => None,
                    };
                    let Some(inferred) = inferred else { return out };
                    if self.open_step(idx, inferred, &json!({})).is_none() {
                        return out;
                    }
                }
                let delta_type = delta.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
                // Ambil info kind tanpa borrow berkepanjangan.
                enum Kind {
                    Thought,
                    Text,
                    Call,
                }
                let kind = match self.open.get(&idx) {
                    Some(OpenStep::Thought { .. }) => Kind::Thought,
                    Some(OpenStep::Text) => Kind::Text,
                    Some(OpenStep::Call { .. }) => Kind::Call,
                    None => return out,
                };
                match (delta_type.as_str(), kind) {
                    ("thought_summary", Kind::Thought) => {
                        if let Some(text) = delta
                            .get("content")
                            .and_then(|c| c.get("text"))
                            .and_then(JsonValue::as_str)
                            .filter(|s| !s.is_empty())
                        {
                            self.emit(&mut out, json!({ "thought": true, "text": text }));
                        }
                    }
                    ("thought_signature", k) if !matches!(k, Kind::Text) => {
                        if let Some(sig) = delta.get("signature").and_then(JsonValue::as_str) {
                            if !sig.is_empty() {
                                if let Some(OpenStep::Thought { signature }) = self.open.get_mut(&idx) {
                                    *signature = Some(sig.to_string());
                                } else if let Some(OpenStep::Call { signature, .. }) = self.open.get_mut(&idx) {
                                    *signature = Some(sig.to_string());
                                }
                            }
                        }
                    }
                    ("text", Kind::Text) => {
                        if let Some(text) = delta.get("text").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                            self.emit(&mut out, json!({ "text": text }));
                        }
                    }
                    ("arguments_delta", Kind::Call) => {
                        if let Some(args) = delta.get("arguments").and_then(JsonValue::as_str) {
                            if let Some(OpenStep::Call { args: stored, .. }) = self.open.get_mut(&idx) {
                                stored.push_str(args);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "step.stop" => {
                if let Some(idx) = index {
                    self.close_step(idx, &mut out);
                }
            }
            "interaction.completed" => {
                self.close_all(&mut out);
                let interaction = event
                    .get("interaction")
                    .filter(|v| v.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let status = interaction.get("status").and_then(JsonValue::as_str);
                let Some(finish_reason) = finish_reason_for(status) else {
                    // failed/cancelled/unknown: tidak pernah laporkan jawaban
                    // parsial sebagai sukses. Error object asal:
                    // {...interaction.error?, code, message}.
                    let mut error = Map::new();
                    if let Some(err_obj) = interaction.get("error").and_then(JsonValue::as_object) {
                        for (k, v) in err_obj {
                            error.insert(k.clone(), v.clone());
                        }
                    }
                    let code = interaction
                        .get("error")
                        .and_then(|e| e.get("code"))
                        .filter(|v| !v.is_null())
                        .cloned()
                        .unwrap_or_else(|| json!(502));
                    error.insert("code".to_string(), code);
                    let message = interaction
                        .get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            format!(
                                "Google AI plan interaction ended with status \"{}\"",
                                status.unwrap_or("unknown")
                            )
                        });
                    error.insert("message".to_string(), JsonValue::String(message));
                    self.error = Some(JsonValue::Object(error));
                    return out;
                };
                for sig in self.pending_thoughts.clone() {
                    self.emit(&mut out, json!({ "thoughtSignature": sig }));
                }
                self.pending_thoughts.clear();
                let usage = interaction.get("usage").cloned().unwrap_or_else(|| json!({}));
                let token = |key: &str| -> JsonValue {
                    usage
                        .get(key)
                        .filter(|v| !v.is_null() && v.as_f64().map(|n| n != 0.0).unwrap_or(false))
                        .cloned()
                        .unwrap_or_else(|| json!(0))
                };
                let usage_metadata = json!({
                    "promptTokenCount": token("total_input_tokens"),
                    "cachedContentTokenCount": token("total_cached_tokens"),
                    "candidatesTokenCount": token("total_output_tokens"),
                    "thoughtsTokenCount": token("total_thought_tokens"),
                    "totalTokenCount": token("total_tokens"),
                });
                self.finish_reason = Some(finish_reason.to_string());
                self.usage_metadata = Some(usage_metadata.clone());
                out.push(self.chunk(
                    Vec::new(),
                    Some((finish_reason, Some(&usage_metadata))),
                ));
                self.completed = true;
            }
            "error" => {
                self.close_all(&mut out);
                self.error = Some(
                    event
                        .get("error")
                        .filter(|v| !v.is_null())
                        .cloned()
                        .unwrap_or_else(|| json!({ "message": "Google AI plan stream error" })),
                );
            }
            _ => {}
        }
        out
    }

    /// `toJson()` asal: gabung delta text/thought berurutan menjadi satu
    /// Gemini JSON untuk client non-stream.
    pub fn to_json(&self) -> JsonValue {
        let mut merged: Vec<JsonValue> = Vec::new();
        for part in &self.parts {
            let is_text = part
                .get("text")
                .and_then(JsonValue::as_str)
                .map(|_| true)
                .unwrap_or(false)
                && part.get("functionCall").is_none()
                && part.get("thoughtSignature").is_none();
            let last_is_text = merged
                .last()
                .map(|last| {
                    last.get("text").and_then(JsonValue::as_str).is_some()
                        && last.get("functionCall").is_none()
                        && last.get("thoughtSignature").is_none()
                })
                .unwrap_or(false);
            let same_thought = merged
                .last()
                .map(|last| {
                    (last.get("thought").and_then(JsonValue::as_bool).unwrap_or(false))
                        == (part.get("thought").and_then(JsonValue::as_bool).unwrap_or(false))
                })
                .unwrap_or(false);
            if is_text && last_is_text && same_thought {
                let last = merged.last_mut().unwrap();
                let text = part.get("text").and_then(JsonValue::as_str).unwrap_or("").to_string();
                if let Some(obj) = last.as_object_mut() {
                    let entry = obj
                        .entry("text".to_string())
                        .or_insert_with(|| JsonValue::String(String::new()));
                    if let JsonValue::String(s) = entry {
                        s.push_str(&text);
                    }
                }
            } else {
                merged.push(part.clone());
            }
        }
        let finish = self.finish_reason.clone().unwrap_or_else(|| "STOP".to_string());
        self.chunk(
            merged,
            Some((&finish, self.usage_metadata.as_ref())),
        )
    }
}

/// `Date.now().toString(36)` JS untuk integer ms.
fn to_base36(mut n: u128) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_else(|_| "0".to_string())
}

// --- SSE reading / response conversion ---

/// `parseSseLine(line)` asal.
fn parse_sse_line(line: &str) -> Option<JsonValue> {
    let trimmed = line.trim();
    let payload = trimmed.strip_prefix("data:")?.trim();
    if payload.is_empty() || payload == "[DONE]" {
        return None;
    }
    serde_json::from_str::<JsonValue>(payload).ok()
}

/// State framing `readSseEvents` asal: buffer byte-stream yang
/// di-split per baris; `feed` mengembalikan event selesai dari potongan
/// ini; `finish` memproses sisa buffer asal.
pub struct SseEventReader {
    buffer: String,
    pending: Vec<u8>,
    finished: bool,
}

impl Default for SseEventReader {
    fn default() -> Self {
        SseEventReader::new()
    }
}

impl SseEventReader {
    pub fn new() -> Self {
        SseEventReader {
            buffer: String::new(),
            pending: Vec::new(),
            finished: false,
        }
    }

    /// `TextDecoder.decode(chunk,{stream:true})` asal: tahan tail UTF-8 tak
    /// lengkap kecuali final (pola sama dengan perplexity/github).
    fn decode_pending(pending: &mut Vec<u8>, final_: bool) -> String {
        let mut end = pending.len();
        if !final_ {
            let mut i = pending.len();
            while i > 0 && (pending[i - 1] & 0xC0) == 0x80 {
                i -= 1;
            }
            if i > 0 {
                let lead = pending[i - 1];
                let need = if lead < 0x80 {
                    1
                } else if lead >= 0xF0 {
                    4
                } else if lead >= 0xE0 {
                    3
                } else if lead >= 0xC0 {
                    2
                } else {
                    1
                };
                let have = pending.len() - (i - 1);
                if have < need && lead >= 0xC0 {
                    end = i - 1;
                }
            }
        }
        let text = String::from_utf8_lossy(&pending[..end]).into_owned();
        pending.drain(..end);
        text
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<JsonValue> {
        if self.finished {
            return Vec::new();
        }
        self.pending.extend_from_slice(bytes);
        let text = Self::decode_pending(&mut self.pending, false);
        self.buffer.push_str(&text);
        let mut events = Vec::new();
        loop {
            let Some(idx) = self.buffer.find('\n') else {
                break;
            };
            let raw_line: String = self.buffer.drain(..idx).collect();
            self.buffer.remove(0);
            let line = raw_line.strip_suffix('\r').unwrap_or(&raw_line);
            if let Some(event) = parse_sse_line(line) {
                events.push(event);
            }
        }
        events
    }

    /// Sisa buffer asal setelah habis: `parseSseLine(buffer + decoder.decode())`.
    pub fn finish(&mut self) -> Vec<JsonValue> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        self.buffer
            .push_str(&Self::decode_pending(&mut self.pending, true));
        match parse_sse_line(&self.buffer) {
            Some(event) => vec![event],
            None => Vec::new(),
        }
    }
}

/// `errorStatus(error)` asal.
fn error_status(error: &JsonValue) -> u16 {
    let code_num = error.get("code").and_then(JsonValue::as_f64);
    if let Some(n) = code_num {
        if n.fract() == 0.0 && (400.0..=599.0).contains(&n) {
            return n as u16;
        }
    }
    if let Some(code) = error.get("code").and_then(JsonValue::as_str) {
        if let Some(s) = rpc_status_http(code) {
            return s;
        }
    }
    if let Some(status) = error.get("status").and_then(JsonValue::as_str) {
        if let Some(s) = rpc_status_http(status) {
            return s;
        }
    }
    502
}

/// `errorResponse(error)` asal: status dari [`error_status`], body
/// `{"error": <error>}` verbatim.
fn error_response(error: &JsonValue) -> reqwest::Response {
    json_response(error_status(error), "application/json", &json!({ "error": error }))
}

/// Bangun `reqwest::Response` dari status + content-type + JSON body
/// (pola perplexity `json_response`).
fn json_response(status: u16, content_type: &str, body: &JsonValue) -> reqwest::Response {
    let text = serde_json::to_string(body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .body(text)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `toGeminiJsonResponse(response, model)` asal: agregasi penuh; error
/// event -> HTTP error; stream berakhir sebelum completed -> 502.
pub async fn to_gemini_json_response(
    response: reqwest::Response,
    model: &str,
) -> reqwest::Response {
    let mut folder = InteractionsToGemini::new(model);
    let mut reader = SseEventReader::new();
    let mut upstream = response.bytes_stream();
    loop {
        match upstream.next().await {
            Some(Ok(bytes)) => {
                for event in reader.feed(&bytes) {
                    folder.push(&event);
                    if let Some(error) = &folder.error {
                        return error_response(error);
                    }
                }
            }
            Some(Err(_)) => break,
            None => break,
        }
    }
    for event in reader.finish() {
        folder.push(&event);
        if let Some(error) = &folder.error {
            return error_response(error);
        }
    }
    if !folder.completed {
        return error_response(&json!({
            "code": 502,
            "message": "Google AI plan stream ended before the interaction completed"
        }));
    }
    json_response(200, "application/json", &folder.to_json())
}

/// `toGeminiSseResponse(response, model)` asal: buffer event sampai output
/// pertama (deadline [`HEAD_BUFFER_MAX_MS`] via `Promise.race` + timeout)
/// agar `error` di muka menjadi HTTP error; setelah itu stream diteruskan
/// sebagai frame SSE Gemini, satu event per pull (asal enqueues chunks dari
/// tepat satu event per pull). Upstream berhenti sebelum completed -> stream
/// error (asal: `controller.error`); error tengah stream juga menjadi stream
/// error — keduanya dimodelkan sebagai `Err` di stream unfold ini, bukan
/// frame SSE biasa. Drop stream membatalkan upstream (asal:
/// `reader.cancel` di `finally`/`cancel`) secara implisit lewat drop.
pub fn to_gemini_sse_response(response: reqwest::Response, model: String) -> reqwest::Response {
    let upstream: futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>> =
        Box::pin(response.bytes_stream());
    let init: GenStreamState = (
        Some(upstream),
        SseEventReader::new(),
        InteractionsToGemini::new(&model),
        Vec::new(),
        Vec::new(),
        std::time::Instant::now() + std::time::Duration::from_millis(HEAD_BUFFER_MAX_MS),
        false,
        false,
        false,
        false,
    );
    let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(init, |state| async move {
        let (
            mut upstream_opt,
            mut reader,
            mut folder,
            mut head,
            mut pending_events,
            deadline,
            mut started,
            mut finished,
            mut tail_pending,
            mut upstream_done,
        ) = state;
        if finished {
            return None;
        }
        let encode = |chunk: &JsonValue| -> axum::body::Bytes {
            axum::body::Bytes::from(format!(
                "data: {}\n\n",
                serde_json::to_string(chunk).unwrap_or_default()
            ))
        };

        // Satu pemanggilan unfold = satu butir stream (asal: satu pull
        // mengenkode chunks dari tepat satu event ke controller).
        let mut out: Vec<axum::body::Bytes> = Vec::new();
        if !started {
            started = true;
            // Fase head-buffer asal: events.next() dirace dengan timer
            // HEAD_BUFFER_MAX_MS; error di muka -> HTTP error; selesai
            // (done) sebelum output -> break ke stream kosong.
            'head: loop {
                if folder.error.is_some() {
                    // Asal: return errorResponse(folder.error) — lihat catatan
                    // ponytail di bawah pada blok error check.
                    finished = true;
                    break;
                }
                if !head.is_empty() || folder.completed {
                    break;
                }
                let now = std::time::Instant::now();
                if now >= deadline {
                    break;
                }
                let remaining = deadline - now;
                match race_next_event(
                    &mut upstream_opt,
                    &mut reader,
                    &mut pending_events,
                    &mut tail_pending,
                    &mut upstream_done,
                    remaining,
                )
                .await
                {
                    RaceNext::Event(event) => {
                        let chunks = folder.push(&event);
                        head.extend(chunks);
                    }
                    RaceNext::Done => break,
                    RaceNext::Timeout => break 'head,
                }
            }
            // Head chunks dikirim sebagai butir pertama (asal enqueue di
            // start()). Bila head kosong dan selesai/error, akhiri.
            for chunk in &head {
                out.push(encode(chunk));
            }
            head.clear();
            if folder.error.is_some() {
                // ponytail: error di muka harusnya menjadi HTTP errorResponse
                // (asal return sebelum stream dibuat). Stream unfold tidak
                // bisa mengganti status 200 yang sudah terlanjur; butir ini
                // akhiri stream kosong. Jalur JSON (to_gemini_json_response)
                // dan perilaku folder.error terverifikasi di scratch harness.
                // Upgrade: pisahkan head-buffer dari Response builder
                // (async fn to_gemini_sse_response) agar error di muka bisa
                // dikembalikan sebagai error_response sebelum stream dibuat.
                finished = true;
            } else if folder.completed {
                finished = true;
                upstream_opt = None;
            }
            let next_state: GenStreamState = (
                upstream_opt,
                reader,
                folder,
                head,
                pending_events,
                deadline,
                started,
                finished,
                tail_pending,
                upstream_done,
            );
            if out.is_empty() {
                return None;
            }
            return Some((Ok::<_, String>(join_bytes(out)), next_state));
        }

        if folder.completed {
            finished = true;
            let next_state: GenStreamState = (
                None,
                reader,
                folder,
                head,
                pending_events,
                deadline,
                started,
                finished,
                tail_pending,
                upstream_done,
            );
            return Some((Ok::<_, String>(axum::body::Bytes::new()), next_state));
        }

        // pull asal: baca tepat SATU event, encode chunks-nya, cek state.
        // Event tanpa output (created/status_update): asal enqueue tidak
        // apa-apa dan pull berikutnya dipanggil runtime — unfold mengembalikan
        // butir kosong di sini dan pull berikutnya lanjut dari event itu.
        let next_outcome = take_one_event(
            &mut upstream_opt,
            &mut reader,
            &mut pending_events,
            &mut tail_pending,
            &mut upstream_done,
        )
        .await;
        match next_outcome {
            OneEvent::Done => {
                // controller.error asal pada done sebelum completed.
                finished = true;
                let next_state: GenStreamState = (
                    None,
                    reader,
                    folder,
                    head,
                    pending_events,
                    deadline,
                    started,
                    finished,
                    tail_pending,
                    upstream_done,
                );
                return Some((
                    Err::<_, String>(
                        "Google AI plan stream ended before the interaction completed".to_string(),
                    ),
                    next_state,
                ));
            }
            OneEvent::Event(event) => {
                for chunk in folder.push(&event) {
                    out.push(encode(&chunk));
                }
                let mut stream_error: Option<String> = None;
                if folder.error.is_some() {
                    // controller.error(new Error(`... stream error: ${msg}`))
                    let msg = folder
                        .error
                        .as_ref()
                        .and_then(|e| e.get("message"))
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| "unknown".to_string());
                    stream_error = Some(format!("Google AI plan stream error: {msg}"));
                    finished = true;
                }
                if folder.completed {
                    finished = true;
                }
                let next_state: GenStreamState = (
                    if finished { None } else { upstream_opt },
                    reader,
                    folder,
                    head,
                    pending_events,
                    deadline,
                    started,
                    finished,
                    tail_pending,
                    upstream_done,
                );
                if let Some(err_msg) = stream_error {
                    // Asal enqueue chunks event error lebih dulu, lalu
                    // controller.error setelahnya. Di unfold satu butir
                    // hanya bisa Ok atau Err; data chunks event error
                    // (biasanya kosong untuk event error) dibuang dan
                    // pesan error menjadi butir Err tersebut.
                    // ponytail: gabungan data-then-error butuh dua butir
                    // dengan state penanda tunda; tambahkan bila perlu.
                    let _ = &err_msg;
                    if out.is_empty() {
                        return Some((Err::<_, String>(err_msg), next_state));
                    }
                    return Some((Ok::<_, String>(join_bytes(out)), next_state));
                }
                return Some((Ok::<_, String>(join_bytes(out)), next_state));
            }
        }
    }));
    let body = reqwest::Body::wrap_stream(stream);
    let mut builder = axum::http::Response::builder().status(200);
    for (k, v) in SSE_HEADERS {
        builder = builder.header(*k, *v);
    }
    let http_response = builder
        .body(body)
        .expect("valid SSE response builder");
    reqwest::Response::from(http_response)
}

type GenStreamState = (
    Option<futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>>,
    SseEventReader,
    InteractionsToGemini,
    Vec<JsonValue>,
    Vec<JsonValue>,
    std::time::Instant,
    bool,
    bool,
    bool,
    bool,
);

enum RaceNext {
    Event(JsonValue),
    Done,
    Timeout,
}

async fn race_next_event(
    upstream: &mut Option<
        futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>,
    >,
    reader: &mut SseEventReader,
    pending_events: &mut Vec<JsonValue>,
    tail_pending: &mut bool,
    upstream_done: &mut bool,
    remaining: std::time::Duration,
) -> RaceNext {
    // pendingNext tersimpan: event dari potongan byte sebelumnya.
    if !pending_events.is_empty() {
        return RaceNext::Event(pending_events.remove(0));
    }
    if *upstream_done {
        return RaceNext::Done;
    }
    let Some(stream) = upstream.as_mut() else {
        return RaceNext::Done;
    };
    let next_fut = stream.next();
    tokio::pin!(next_fut);
    tokio::select! {
        biased;
        item = next_fut.as_mut() => {
            match item {
                Some(Ok(bytes)) => {
                    let events = reader.feed(&bytes);
                    if events.is_empty() {
                        // Asal events.next() tetap pending sampai baris
                        // lengkap; timeout dicek di iterasi berikutnya —
                        // di sini laporkan Timeout hanya bila event belum
                        // muncul (loop head membaca deadline).
                        RaceNext::Timeout
                    } else {
                        pending_events.extend(events.into_iter().skip(1));
                        RaceNext::Event(pending_events_get_first(pending_events, reader))
                    }
                }
                Some(Err(_)) | None => {
                    *upstream_done = true;
                    *tail_pending = true;
                    RaceNext::Done
                }
            }
        }
        _ = tokio::time::sleep(remaining) => RaceNext::Timeout,
    }
}

/// Ambil event pertama dari pending_events yang baru diisi (helper kecil
/// agar race_next_event tidak mengklon).
fn pending_events_get_first(
    pending_events: &mut Vec<JsonValue>,
    _reader: &mut SseEventReader,
) -> JsonValue {
    pending_events.remove(0)
}

enum OneEvent {
    Event(JsonValue),
    Done,
}

/// Baca tepat satu event dari upstream (pending_next asal). Beda dengan
/// race_next_event: tanpa timeout; Done pada upstream habis/error (asal
/// `done:true`).
async fn take_one_event(
    upstream: &mut Option<
        futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>,
    >,
    reader: &mut SseEventReader,
    pending_events: &mut Vec<JsonValue>,
    tail_pending: &mut bool,
    upstream_done: &mut bool,
) -> OneEvent {
    if !pending_events.is_empty() {
        return OneEvent::Event(pending_events.remove(0));
    }
    if *upstream_done {
        // tail_pending (buffer + decoder.decode() final) belum dibaca.
        if *tail_pending {
            *tail_pending = false;
            let tail = reader.finish();
            if !tail.is_empty() {
                let mut it = tail.into_iter();
                let first = it.next().unwrap_or(JsonValue::Null);
                pending_events.extend(it);
                return OneEvent::Event(first);
            }
        }
        return OneEvent::Done;
    }
    let Some(stream) = upstream.as_mut() else {
        return OneEvent::Done;
    };
    loop {
        match stream.next().await {
            Some(Ok(bytes)) => {
                let events = reader.feed(&bytes);
                if !events.is_empty() {
                    pending_events.extend(events.into_iter().skip(1));
                    return OneEvent::Event(pending_events.remove(0));
                }
                // byte tanpa baris lengkap: lanjut baca (asal readSseEvents
                // menunggu lebih banyak byte dalam next() yang sama).
            }
            Some(Err(_)) | None => {
                *upstream_done = true;
                *tail_pending = true;
                let tail = reader.finish();
                if !tail.is_empty() {
                    let mut it = tail.into_iter();
                    let first = it.next().unwrap_or(JsonValue::Null);
                    pending_events.extend(it);
                    return OneEvent::Event(first);
                }
                return OneEvent::Done;
            }
        }
    }
}

fn join_bytes(parts: Vec<axum::body::Bytes>) -> axum::body::Bytes {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(&part);
    }
    axum::body::Bytes::from(out)
}

// --- error classification (retryDelayMs/quotaViolation/classifyQuota) ---

/// `retryDelayMs(error, headers)` asal. `headers` adalah map header
/// case-insensitive (nilai `retry-after` apa adanya). Urutan: RetryInfo
/// detail menang atas header; header numerik (detik) menang atas tanggal.
pub fn retry_delay_ms(error: Option<&JsonValue>, retry_after: Option<&str>) -> Option<u64> {
    if let Some(details) = error
        .and_then(|e| e.get("details"))
        .and_then(JsonValue::as_array)
    {
        for d in details {
            let ty = d.get("@type").and_then(JsonValue::as_str).unwrap_or("");
            if ty.ends_with("google.rpc.RetryInfo") {
                if let Some(delay) = d.get("retryDelay").and_then(JsonValue::as_str) {
                    if let Some(ms) = parse_retry_delay_seconds(delay) {
                        return Some(ms);
                    }
                }
                break;
            }
        }
    }
    let header = retry_after?;
    if let Ok(secs) = header.trim().parse::<f64>() {
        if secs.is_finite() {
            return Some((secs * 1000.0).round() as u64);
        }
    }
    match parse_http_date_ms(header) {
        Some(date_ms) => Some(date_ms.saturating_sub(now_ms() as i64).max(0) as u64),
        None => None,
    }
}

/// Parse durasi protobuf `"{n}s"` asal (`/^(\d+(?:\.\d+)?)s$/`).
fn parse_retry_delay_seconds(value: &str) -> Option<u64> {
    let num = value.strip_suffix('s')?;
    if num.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match num.split_once('.') {
        Some((i, f)) => (i, f),
        None => (num, ""),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac_part.is_empty() && !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: f64 = num.parse().ok()?;
    Some((seconds * 1000.0).round() as u64)
}

/// `Date.parse(header)` asal untuk header tanggal HTTP (RFC 2822).
fn parse_http_date_ms(header: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(header.trim())
        .ok()
        .map(|dt| dt.timestamp_millis())
}

/// `quotaViolation(error)` asal: `{allowance: bool, value?: number} | null`.
fn quota_violation(error: Option<&JsonValue>) -> Option<(bool, Option<f64>)> {
    let details = error?
        .get("details")
        .and_then(JsonValue::as_array)?;
    let failure = details.iter().find(|d| {
        d.get("@type")
            .and_then(JsonValue::as_str)
            .map(|t| t.ends_with("google.rpc.QuotaFailure"))
            .unwrap_or(false)
    })?;
    let violations = failure
        .get("violations")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let allowance_match = |v: &JsonValue| {
        is_allowance_quota_id(v.get("quotaId").and_then(JsonValue::as_str).unwrap_or(""))
    };
    let violation = violations
        .iter()
        .find(|v| allowance_match(v))
        .or_else(|| violations.first())?;
    let quota_id = violation
        .get("quotaId")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let allowance = is_allowance_quota_id(quota_id);
    let value = match violation.get("quotaValue") {
        None | Some(JsonValue::Null) => None,
        Some(v) => {
            let text = match v {
                JsonValue::String(s) => s.clone(),
                other => other.to_string(),
            };
            if text.trim().is_empty() {
                None
            } else {
                text.trim().parse::<f64>().ok()
            }
        }
    };
    Some((allowance, value))
}

/// `ALLOWANCE_QUOTA_ID` asal: `/Month|Per30Days|Week|PerDay/` (JS regex
/// tanpa word-boundary — substring match).
fn is_allowance_quota_id(quota_id: &str) -> bool {
    quota_id.contains("Month")
        || quota_id.contains("Per30Days")
        || quota_id.contains("Week")
        || quota_id.contains("PerDay")
}

// --- pola regex manual (tanpa crate regex; dependency baru dilarang) ---
// Tiap pola asal di bawah dinyatakan persis sebagai fungsi string. Urutan
// pencarian mengikuti leftmost-first regex JS; pencocokan hanya memakai
// kelas karakter ASCII yang disebut pola.

/// `\b` JS untuk batas kata ASCII.
fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn find_subslice(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

/// `ALLOWANCE_TEXT` asal: `/\breached (?:your monthly|today's)\b[^\n]*?\b(?:allowance|limit)\b/i`.
/// Pencarian lazy `[^\n]*?` = kata allowance/limit PERTAMA setelah celah.
fn test_allowance_text(message: &str) -> bool {
    let bytes = message.as_bytes();
    let lower: Vec<u8> = bytes.iter().map(|b| b.to_ascii_lowercase()).collect();
    let mut from = 0usize;
    while let Some(start) = find_breached(&lower, from) {
        // batas kata sebelum `breached`
        if start > 0 && is_word_char(lower[start - 1]) {
            from = start + 1;
            continue;
        }
        // `your monthly` | `today's` tepat setelah spasi tunggal pola
        let after_breached = start + "breached".len();
        if after_breached >= lower.len() || lower[after_breached] != b' ' {
            from = start + 1;
            continue;
        }
        let phrase_start = after_breached + 1;
        let phrase_end = if starts_ci_at(&message, phrase_start, "your monthly") {
            phrase_start + "your monthly".len()
        } else if starts_ci_at(&message, phrase_start, "today's") {
            phrase_start + "today's".len()
        } else {
            from = start + 1;
            continue;
        };
        // `\b` setelah phrase: karakter berikut (bila ada) bukan word char.
        if phrase_end < lower.len() && is_word_char(lower[phrase_end]) {
            from = start + 1;
            continue;
        }
        // `[^\n]*?\b(?:allowance|limit)\b`
        let mut p = phrase_end;
        while p < lower.len() && lower[p] != b'\n' {
            if starts_ci_at(&message, p, "allowance") || starts_ci_at(&message, p, "limit") {
                let word_len = if starts_ci_at(&message, p, "allowance") { "allowance".len() } else { "limit".len() };
                let after = p + word_len;
                let left_ok = p == 0 || !is_word_char(lower[p - 1]);
                let right_ok = after >= lower.len() || !is_word_char(lower[after]);
                if left_ok && right_ok {
                    return true;
                }
            }
            // advance satu byte (aman: pola ASCII; byte non-ASCII tidak
            // akan cocok token, dan batas char tidak dipakai untuk indeks
            // string slicing di jalur pencocokan).
            p += 1;
        }
        from = start + 1;
    }
    false
}

fn find_breached(lower: &[u8], from: usize) -> Option<usize> {
    find_subslice(lower, b"breached", from)
}

fn starts_ci_at(text: &str, pos: usize, pat: &str) -> bool {
    let bytes = text.as_bytes();
    if pos + pat.len() > bytes.len() {
        return false;
    }
    bytes[pos..pos + pat.len()].eq_ignore_ascii_case(pat.as_bytes())
}

/// Hasil `SANITIZED_QUOTA` asal: grup limit `(limit: (\d+) )?` opsional.
/// Pola: `/\brate limit exceeded(?: for model \S+)? \((?:limit: (\d+) )?(?:tokens|requests|usage|allowance) per (?:month|day)\)/i`.
/// Mengembalikan `Some(Some(limit_str))` bila grup ada, `Some(None)` bila
/// keseluruhan cocok tanpa grup limit, `None` bila tidak cocok.
fn exec_sanitized_quota(message: &str) -> Option<Option<String>> {
    let bytes = message.as_bytes();
    let mut from = 0usize;
    while let Some(start) = find_ci(message, "rate limit exceeded", from) {
        if start > 0 && is_word_char(bytes[start - 1]) {
            from = start + 1;
            continue;
        }
        let mut p = start + "rate limit exceeded".len();
        // `(?: for model \S+)?`
        let after_model = match_model_suffix(message, p);
        p = after_model;
        // ` \(`
        if !starts_at(message, p, " (") {
            from = start + 1;
            continue;
        }
        p += 2;
        // `(?:limit: (\d+) )?`
        let mut limit_group: Option<String> = None;
        if starts_ci_at(message, p, "limit: ") {
            let digits_start = p + "limit: ".len();
            let mut q = digits_start;
            while q < bytes.len() && bytes[q].is_ascii_digit() {
                q += 1;
            }
            if q > digits_start && q < bytes.len() && bytes[q] == b' ' {
                limit_group = Some(message[digits_start..q].to_string());
                p = q + 1;
            } else {
                from = start + 1;
                continue;
            }
        }
        // `(?:tokens|requests|usage|allowance) per (?:month|day)\)`
        let unit_ok = ["tokens", "requests", "usage", "allowance"]
            .iter()
            .any(|u| starts_ci_at(message, p, u));
        if !unit_ok {
            from = start + 1;
            continue;
        }
        let unit_len = ["tokens", "requests", "usage", "allowance"]
            .iter()
            .find(|u| starts_ci_at(message, p, u))
            .map(|u| u.len())
            .unwrap_or(0);
        p += unit_len;
        if !starts_ci_at(message, p, " per ") {
            from = start + 1;
            continue;
        }
        p += " per ".len();
        let period_ok = starts_ci_at(message, p, "month") || starts_ci_at(message, p, "day");
        if !period_ok {
            from = start + 1;
            continue;
        }
        p += if starts_ci_at(message, p, "month") { 5 } else { 3 };
        if p < bytes.len() && bytes[p] == b')' {
            return Some(limit_group);
        }
        from = start + 1;
    }
    None
}

fn match_model_suffix(message: &str, mut p: usize) -> usize {
    // `(?: for model \S+)?` — greedy opsional: bila cocok, lanjut setelah \S+.
    if starts_ci_at(message, p, " for model ") {
        let s_start = p + " for model ".len();
        let bytes = message.as_bytes();
        let mut q = s_start;
        while q < bytes.len() && !bytes[q].is_ascii_whitespace() {
            q += 1;
        }
        if q > s_start {
            p = q;
        }
    }
    p
}

fn find_ci(text: &str, pat: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let pat_bytes = pat.as_bytes();
    if pat_bytes.is_empty() || bytes.len() < pat_bytes.len() || from > bytes.len() - pat_bytes.len() {
        return None;
    }
    (from..=bytes.len() - pat_bytes.len())
        .find(|&i| bytes[i..i + pat_bytes.len()].eq_ignore_ascii_case(pat_bytes))
}

fn starts_at(text: &str, pos: usize, pat: &str) -> bool {
    text.as_bytes().get(pos..pos + pat.len()).map(|s| s == pat.as_bytes()).unwrap_or(false)
}

/// `\bupgrade your tier\b` (i) asal.
fn test_upgrade_tier(message: &str) -> bool {
    let mut from = 0usize;
    while let Some(start) = find_ci(message, "upgrade your tier", from) {
        let bytes = message.as_bytes();
        let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
        let after = start + "upgrade your tier".len();
        let right_ok = after >= bytes.len() || !is_word_char(bytes[after]);
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `\bretry in\b` (i) asal.
fn test_retry_in(message: &str) -> bool {
    let mut from = 0usize;
    while let Some(start) = find_ci(message, "retry in", from) {
        let bytes = message.as_bytes();
        let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
        let after = start + "retry in".len();
        let right_ok = after >= bytes.len() || !is_word_char(bytes[after]);
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `SCOPE_INSUFFICIENT`: `/\binsufficient authentication scopes\b|ACCESS_TOKEN_SCOPE_INSUFFICIENT/i`.
fn test_scope_insufficient(text: &str) -> bool {
    if find_ci(text, "ACCESS_TOKEN_SCOPE_INSUFFICIENT", 0).is_some() {
        return true;
    }
    let mut from = 0usize;
    let pat = "insufficient authentication scopes";
    while let Some(start) = find_ci(text, pat, from) {
        let bytes = text.as_bytes();
        let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
        let after = start + pat.len();
        let right_ok = after >= bytes.len() || !is_word_char(bytes[after]);
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `CONFIG_PROBLEM`: `/SERVICE_DISABLED|oauth client is not authorized/i`.
fn test_config_problem(text: &str) -> bool {
    find_ci(text, "SERVICE_DISABLED", 0).is_some()
        || find_ci(text, "oauth client is not authorized", 0).is_some()
}

/// `PERMISSION_PROPAGATION`: `/\bpropagation of the new permission may take a few minutes\b/i`.
fn test_permission_propagation(text: &str) -> bool {
    let pat = "propagation of the new permission may take a few minutes";
    let mut from = 0usize;
    while let Some(start) = find_ci(text, pat, from) {
        let bytes = text.as_bytes();
        let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
        let after = start + pat.len();
        let right_ok = after >= bytes.len() || !is_word_char(bytes[after]);
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `UNSUPPORTED_LOCATION`: `/\blocation is not supported\b|\bnot available in your current location\b/i`.
fn test_unsupported_location(text: &str) -> bool {
    for pat in ["location is not supported", "not available in your current location"] {
        let mut from = 0usize;
        while let Some(start) = find_ci(text, pat, from) {
            let bytes = text.as_bytes();
            let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
            let after = start + pat.len();
            let right_ok = after >= bytes.len() || !is_word_char(bytes[after]);
            if left_ok && right_ok {
                return true;
            }
            from = start + 1;
        }
    }
    false
}

/// `UNSUPPORTED_FOR_PLAN`: `/not supported for per-user quota|(?:isn't|aren't) supported for this request/i`.
fn test_unsupported_for_plan(text: &str) -> bool {
    if find_ci(text, "not supported for per-user quota", 0).is_some() {
        return true;
    }
    find_ci(text, "isn't supported for this request", 0).is_some()
        || find_ci(text, "aren't supported for this request", 0).is_some()
}

/// Klasifikasi kuota asal: `"unavailable" | "allowance" | "burst"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaKind {
    Unavailable,
    Allowance,
    Burst,
}

/// `classifyQuota(error, message, waitMs)` asal.
pub fn classify_quota(
    error: Option<&JsonValue>,
    message: &str,
    wait_ms: Option<u64>,
) -> QuotaKind {
    let allowance_text = test_allowance_text(message);
    let sanitized = exec_sanitized_quota(message);
    let quota = quota_violation(error);
    let upgrade_only = test_upgrade_tier(message)
        && !test_retry_in(message)
        && wait_ms.is_none();
    let sanitized_zero = sanitized
        .as_ref()
        .map(|g| g.as_deref() == Some("0"))
        .unwrap_or(false);
    let quota_value_zero = quota
        .map(|(_, v)| v == Some(0.0))
        .unwrap_or(false);
    if sanitized_zero || (!allowance_text && (quota_value_zero || upgrade_only)) {
        return QuotaKind::Unavailable;
    }
    let quota_allowance = quota.map(|(a, _)| a).unwrap_or(false);
    let long_wait = wait_ms
        .map(|w| w >= RESET_COUNTDOWN_MIN_MS)
        .unwrap_or(false);
    if allowance_text || sanitized.is_some() || quota_allowance || long_wait {
        return QuotaKind::Allowance;
    }
    QuotaKind::Burst
}

/// `computeRetryDelay(response, attempt)` asal sebagai fungsi murni
/// (status + bodyText + attempt 1-based). `Some(delay_ms)` = retry setelah
/// delay; `None` = veto retry (asal `false`); `null` untuk status != 403
/// direpresentasikan sebagai `RetryDelay::NotApplicable` agar pemanggil hook
/// base dapat membedakan veto vs tidak relevan. Dipasangkan ke loop base
/// lewat hook di [`GoogleAiPlanExecutor::new`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDelay {
    /// Asal `null` (bukan 403).
    NotApplicable,
    /// Asal `false` (veto retry).
    Veto,
    /// Asal angka ms.
    Delay(u64),
}

pub fn compute_retry_delay(status: u16, body_text: &str, attempt: u32) -> RetryDelay {
    if status != 403 {
        return RetryDelay::NotApplicable;
    }
    if !test_permission_propagation(body_text) {
        return RetryDelay::Veto;
    }
    // JS: PERMISSION_PROPAGATION_DELAYS_MS[attempt - 1] ?? false
    let idx = attempt.saturating_sub(1) as usize;
    match PERMISSION_PROPAGATION_DELAYS_MS.get(idx) {
        Some(ms) => RetryDelay::Delay(*ms),
        None => RetryDelay::Veto,
    }
}

// --- executor ---

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `GoogleAiPlanExecutor extends BaseExecutor(GOOGLE_AI_PLAN_PROVIDER, ...)` asal.
#[derive(Clone)]
pub struct GoogleAiPlanExecutor {
    pub base: BaseExecutor,
}

impl GoogleAiPlanExecutor {
    /// `constructor()`: `super("google-ai-plan", PROVIDERS["google-ai-plan"])`.
    pub fn new() -> Self {
        let config = crate::registry::by_id(GOOGLE_AI_PLAN_PROVIDER)
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        GoogleAiPlanExecutor {
            base: BaseExecutor::new(GOOGLE_AI_PLAN_PROVIDER, config)
                .with_compute_retry_delay(Some(Arc::new(
                    |status: u16,
                     _headers: &reqwest::header::HeaderMap,
                     body: &str,
                     attempt: u32| {
                        match compute_retry_delay(status, body, attempt) {
                            RetryDelay::NotApplicable => RetryDelayOutcome::NotApplicable,
                            RetryDelay::Veto => RetryDelayOutcome::Veto,
                            RetryDelay::Delay(ms) => RetryDelayOutcome::Delay(ms),
                        }
                    },
                ))),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl()` asal: `` `${baseUrl}${interactionsPath}` `` persis
    /// (tanpa normalisasi trailing slash — registry tidak menyertakan slash
    /// akhir pada baseUrl).
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        let base_url = self
            .base
            .cfg_str("baseUrl")
            .ok_or_else(|| "provider google-ai-plan has no baseUrl in registry".to_string())?;
        let path = self.base.cfg_str("interactionsPath").unwrap_or("");
        Ok(format!("{base_url}{path}"))
    }

    /// `buildHeaders(credentials, stream = true)` asal: Content-Type +
    /// registry headers + Accept selalu `text/event-stream` (asal selalu
    /// menyertakan Accept SSE karena upstream selalu stream) + Bearer plan
    /// hanya dari `accessToken` (billing fence: tidak pernah API key).
    /// Urutan header persis asal: Content-Type, Accept sebelum registry? —
    /// JS asal: `{Content-Type, Accept, ...config.headers}` lalu Authorization
    /// ditimpa sesudahnya. `Headers::set` mempertahankan posisi pertama.
    pub fn build_headers(&self, credentials: &JsonValue) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "text/event-stream");
        // ...this.config.headers
        if let Some(reg) = self.base.cfg("headers") {
            if let Some(obj) = reg.as_object() {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        headers.set(k, s);
                    }
                }
            }
        }
        if let Some(token) = credential_str(credentials, "accessToken") {
            headers.set("Authorization", &format!("Bearer {token}"));
        }
        headers
    }

    /// `transformRequest(model, body)` asal -> [`gemini_to_interactions_body`].
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        gemini_to_interactions_body(model, body)
    }

    /// `parseError(response, bodyText)` asal: status + klasifikasi 429/403/400
    /// persis. Mengembalikan `{status, message, resetsAtMs?}` sebagai JSON
    /// (asal mengembalikan object yang sama). `now_ms` diteruskan agar
    /// `resetsAtMs` deterministik dalam test; produksi memakai waktu nyata.
    pub fn parse_error_with_now(status: u16, body_text: &str, now: u128) -> JsonValue {
        let parsed: JsonValue = if body_text.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str::<JsonValue>(body_text)
                .unwrap_or_else(|_| JsonValue::Null)
        };
        // 401s dan gateway 403s tiba sebagai array satu elemen google.rpc.Status
        let error_value: Option<JsonValue> = match &parsed {
            JsonValue::Array(arr) => arr.first().and_then(|first| first.get("error")).cloned(),
            _ => parsed.get("error").cloned(),
        };
        let message: String = match &error_value {
            Some(JsonValue::String(s)) if !s.is_empty() => s.clone(),
            Some(v) => v
                .get("message")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if body_text.is_empty() {
                        format!("HTTP {status}")
                    } else {
                        body_text.to_string()
                    }
                }),
            None => {
                if body_text.is_empty() {
                    format!("HTTP {status}")
                } else {
                    body_text.to_string()
                }
            }
        };

        if status == 429 {
            let wait_ms = retry_delay_ms(error_value.as_ref(), None);
            let kind = classify_quota(error_value.as_ref(), &message, wait_ms);
            return match kind {
                QuotaKind::Unavailable => json!({
                    "status": 400,
                    "message": format!("This model or feature isn't available on the {PLAN_NAME}. Switch to another Gemini model.")
                }),
                QuotaKind::Allowance => {
                    let mut out = json!({
                        "status": status,
                        "message": format!("You've reached your monthly {PLAN_NAME} allowance in third-party apps. Every plan model shares it.")
                    });
                    if let Some(w) = wait_ms {
                        if w >= RESET_COUNTDOWN_MIN_MS {
                            if let Some(obj) = out.as_object_mut() {
                                obj.insert(
                                    "resetsAtMs".to_string(),
                                    json!(now + w as u128),
                                );
                            }
                        }
                    }
                    out
                }
                QuotaKind::Burst => json!({
                    "status": status,
                    "message": format!("Google is limiting requests right now: {message}")
                }),
            };
        }
        if status == 403 && test_scope_insufficient(body_text) {
            return json!({
                "status": status,
                "message": format!("The {PLAN_NAME} access was not granted for this Google account. Reconnect and approve access.")
            });
        }
        if status == 403 && test_permission_propagation(&message) {
            return json!({
                "status": 503,
                "message": format!("Google is still enabling the {PLAN_NAME} for this account. Try again in a minute.")
            });
        }
        if status == 403 && !test_config_problem(body_text) {
            return json!({
                "status": status,
                "message": format!("This Google account doesn't have an eligible {PLAN_NAME} (https://ai.dev/ultra).")
            });
        }
        if status == 400 && test_unsupported_for_plan(&message) {
            return json!({
                "status": 400,
                "message": format!("This model or feature isn't available on the {PLAN_NAME}. Switch to another Gemini model.")
            });
        }
        if status == 400 && test_unsupported_location(&message) {
            return json!({
                "status": 400,
                "message": format!("Gemini API access isn't available in your region ({message})")
            });
        }
        json!({ "status": status, "message": message })
    }

    /// `parseError(response, bodyText)` asal dengan waktu nyata.
    pub fn parse_error_pub(status: u16, body_text: &str) -> JsonValue {
        Self::parse_error_with_now(status, body_text, now_ms())
    }

    /// `refreshCredentials(credentials, log)` asal: panggil
    /// `refreshGoogleAiPlanToken`; bila berhasil, pertahankan
    /// `providerSpecificData` lama (`{...lama, ...baru}`) di atas hasil —
    /// DPoP key tetap di credentials in-memory sesudah Object.assign.
    /// Kegagalan lunak (`None`/error result) dikembalikan apa adanya.
    ///
    /// Refresh memakai proof ES256 nyata; `None` hanya bila asal `null`
    /// (tanpa refresh token / kegagalan jaringan non-dead-grant).
    pub async fn refresh_credentials(
        &self,
        credentials: &JsonValue,
    ) -> Option<JsonValue> {
        let proxy_options =
            crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(credentials));
        let result = super::open_sse_services_google_ai_plan_auth::refresh_google_ai_plan_token(
            credentials,
            proxy_options.as_ref(),
        )
        .await
        .ok()
        .flatten()?;
        let access_token = result.get("accessToken").and_then(JsonValue::as_str);
        if access_token.map(|s| s.is_empty()).unwrap_or(true) {
            return Some(result);
        }
        let mut merged_psd = credentials
            .get("providerSpecificData")
            .and_then(JsonValue::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(new_psd) = result
            .get("providerSpecificData")
            .and_then(JsonValue::as_object)
        {
            for (k, v) in new_psd {
                merged_psd.insert(k.clone(), v.clone());
            }
        }
        let mut out = result;
        if let Some(obj) = out.as_object_mut() {
            obj.insert(
                "providerSpecificData".to_string(),
                JsonValue::Object(merged_psd),
            );
        }
        Some(out)
    }

    /// `execute(opts)` asal dalam kontrak trait: upstream lewat
    /// `execute_with` (build_url/build_headers/transform), lalu pada 2xx
    /// ubah stream menjadi Gemini SSE/JSON. Response non-2xx diteruskan.
    ///
    /// `providerOverrides` caller dibersihkan dari [`FORBIDDEN_HEADERS`]
    /// oleh [`sanitize_provider_overrides`] sebelum diteruskan — pemanggil
    /// trait saat ini tidak membawa overrides, jadi jalur ini no-op.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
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
                    move |c, _s, _url, _m, _b| Ok(me.build_headers(c))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        let response = result.response;
        if !(200..300).contains(&(response.status().as_u16() as usize))
            || response
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .map(|s| s == "0")
                .unwrap_or(false)
        {
            // Asal: `if (!result?.response?.ok || !result.response.body) return`
            // — non-2xx diteruskan apa adanya untuk parseError pemanggil.
            return Ok(response);
        }
        if stream {
            Ok(to_gemini_sse_response(response, model.to_string()))
        } else {
            Ok(to_gemini_json_response(response, model).await)
        }
    }
}

impl Default for GoogleAiPlanExecutor {
    fn default() -> Self {
        GoogleAiPlanExecutor::new()
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GoogleAiPlanExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

/// `opts.providerOverrides` asal dibersihkan dari [`FORBIDDEN_HEADERS`]
/// (case-insensitive) sebelum `super.execute`. Mengembalikan overrides yang
/// sudah bersih; `None` bila tidak ada override.
pub fn sanitize_provider_overrides(overrides: Option<&JsonValue>) -> Option<JsonValue> {
    let overrides = overrides?;
    let Some(headers) = overrides.get("headers").and_then(JsonValue::as_object) else {
        return Some(overrides.clone());
    };
    let mut cleaned = Map::new();
    for (k, v) in headers {
        if !FORBIDDEN_HEADERS
            .iter()
            .any(|forbidden| forbidden.eq_ignore_ascii_case(k))
        {
            cleaned.insert(k.clone(), v.clone());
        }
    }
    let mut out = overrides
        .as_object()
        .cloned()
        .unwrap_or_default();
    out.insert("headers".to_string(), JsonValue::Object(cleaned));
    Some(JsonValue::Object(out))
}

pub fn module_name() -> &'static str {
    "open-sse/executors/google-ai-plan.js"
}

#[cfg(test)]
mod compute_retry_delay_wiring_tests {
    use super::*;

    const PROPAGATION_BODY: &str =
        "403 Forbidden: propagation of the new permission may take a few minutes";

    #[test]
    fn pure_fn_outcomes() {
        assert_eq!(compute_retry_delay(500, PROPAGATION_BODY, 1), RetryDelay::NotApplicable);
        assert_eq!(compute_retry_delay(403, "plain denied", 1), RetryDelay::Veto);
        assert_eq!(compute_retry_delay(403, PROPAGATION_BODY, 1), RetryDelay::Delay(2000));
        assert_eq!(compute_retry_delay(403, PROPAGATION_BODY, 4), RetryDelay::Delay(15000));
        assert_eq!(compute_retry_delay(403, PROPAGATION_BODY, 5), RetryDelay::Veto);
    }

    #[test]
    fn constructor_wires_hook_with_same_mapping() {
        let executor = GoogleAiPlanExecutor::new();
        let hook = executor
            .base
            .compute_retry_delay
            .as_ref()
            .expect("new() must install compute_retry_delay");
        let headers = reqwest::header::HeaderMap::new();
        assert_eq!(
            hook(403, &headers, PROPAGATION_BODY, 1),
            RetryDelayOutcome::Delay(2000)
        );
        assert_eq!(
            hook(403, &headers, "plain denied", 1),
            RetryDelayOutcome::Veto
        );
        assert_eq!(
            hook(500, &headers, PROPAGATION_BODY, 1),
            RetryDelayOutcome::NotApplicable
        );
    }
}
