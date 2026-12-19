//! Port dari 9router `open-sse/translator/concerns/paramSupport.js`.
//! Strip request params a given provider/model rejects upstream (e.g. HTTP 400).
//! Config-driven: add a rule instead of scattering `delete body.x` across executors.
//! Mapping nama JS->Rust: `stripUnsupportedParams` -> `strip_unsupported_params`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Regex JS diterjemahkan manual case-insensitive (`contains`/`starts_with`
//!   pada string yang di-lowercase; urutan rule `STRIP_RULES` dipertahankan
//!   persis, cek provider `rule.provider !== provider` persis).
//! - `stripUnsupportedParams(provider, model, body)` JS me-mutasi `body`
//!   in-place dan mengembalikan body yang sama; di Rust body adalah
//!   `&mut Value`. Guard JS `!model || !body || typeof body !== "object"`
//!   menjadi: `model: Option<&str>` kosong/`None` -> no-op; body non-object
//!   (string/array/number/…) -> `as_object_mut` None -> no-op, sama target.
//! - `getCapabilitiesForModel(provider, model).maxOutput` JS (selalu number
//!   di port capabilities 9router-rs) dibaca sebagai `i64` lalu dikonversi ke
//!   `f64` untuk clamp; JS `Number.isFinite` dipertahankan via cek
//!   `model_ceiling > 0` + `is_finite()`.
//! - `delete body[from]` + `body[to] = body[from]` (renameParams asal):
//!   di Rust rename adalah remove-then-insert — key target berpindah ke
//!   urutan insert terakhir, bukan dipertahankan di posisi asal. JS
//!   mempertahankan posisi target baru di akhir juga untuk key yang baru
//!   dibuat (property dibuat saat assignment), jadi hasil JSON serialisasi
//!   sama untuk kasus umum; key order hanya berbeda bila `to` sudah ada
//!   di posisi tengah (JS mempertahankannya, Rust memindahkannya ke akhir).
//!   ponytail: rename di 9router-rs memakai remove+insert; bila urutan key
//!   `to` sensitif, ganti dengan rebuild object mempertahankan urutan.

// ponytail: `matches`/`contains_ci` manual di file ini mengikuti pola
// `contains_ci` kecil di executors/default.rs lokal (`strip_unsupported_params`
// slice executor) — rule matcher tetap di sini karena file executor punya
// salinan ringkas sendiri yang memanggil fungsi ini (lihat default.rs:867).
// Upgrade path: satukan saat default.rs executor beralih ke fungsi ini.

use serde_json::{Map, Value};

/// Satu rule `STRIP_RULES` asal. Field yang absen di JS rule (`undefined`)
/// menjadi `None`/false di Rust; `drop`/`dropMessageFields` kosong berarti
/// rule itu tidak punya daftar tersebut (JS `rule.drop || []`).
struct StripRule {
    provider: Option<&'static str>,
    matches: fn(&str) -> bool,
    drop: &'static [&'static str],
    rename_params: &'static [(&'static str, &'static str)],
    drop_message_fields: &'static [&'static str],
    rename_message_fields: &'static [(&'static str, &'static str)],
    flatten_content: bool,
    clamp_to_model_max_output: bool,
    max_output_cap: Option<i64>,
    coerce_tool_schema_numbers: bool,
}

fn match_always(_model: &str) -> bool {
    true
}
fn contains_ci(model: &str, needle: &str) -> bool {
    model.to_lowercase().contains(needle)
}
fn match_claude(m: &str) -> bool {
    contains_ci(m, "claude")
}
fn match_gpt_54(m: &str) -> bool {
    contains_ci(m, "gpt-5.4")
}
fn match_github_claude(m: &str) -> bool {
    // (m) => /claude/i.test(m) && !/claude.*(opus|sonnet).*4\.6/i.test(m)
    if !contains_ci(m, "claude") {
        return false;
    }
    let lower = m.to_lowercase();
    // /claude.*(opus|sonnet).*4\.6/ — urutan claude < opus|sonnet < 4.6
    let Some(ci) = lower.find("claude") else { return true };
    let rest = &lower[ci + "claude".len()..];
    let has_mid = ["opus", "sonnet"].iter().any(|w| rest.contains(w));
    if !has_mid {
        return true;
    }
    // Cari "4.6" sesudah kata opus/sonnet pertama yang muncul.
    let mid_pos = ["opus", "sonnet"]
        .iter()
        .filter_map(|w| rest.find(w))
        .min()
        .unwrap_or(usize::MAX);
    let after = &rest[mid_pos..];
    !after.contains("4.6")
}
fn match_glm5(m: &str) -> bool {
    contains_ci(m, "glm-5")
}
fn match_kimi(m: &str) -> bool {
    contains_ci(m, "kimi")
}
fn match_nvidia_minimax(m: &str) -> bool {
    contains_ci(m, "minimax")
}
fn match_opencode_deepseek(m: &str) -> bool {
    m.to_lowercase().starts_with("deepseek")
}
fn match_muse_ember(m: &str) -> bool {
    // /^muse-ember-1\.1-free(?:\([^()]+\))?$/i — manual: prefix persis
    // "muse-ember-1.1-free" lalu opsional "(...)" berisi non-kurung non-kosong,
    // lalu akhir string. JS `\s*` tidak ada di pola ini (tidak ada spasi ekor).
    let lower = m.to_lowercase();
    let prefix = "muse-ember-1.1-free";
    if lower == prefix {
        return true;
    }
    let Some(rest) = lower.strip_prefix(prefix) else { return false };
    if rest.starts_with('(') && rest.ends_with(')') && rest.len() >= 3 {
        let inner = &rest[1..rest.len() - 1];
        return !inner.is_empty() && !inner.contains('(') && !inner.contains(')');
    }
    false
}

/// `STRIP_RULES` asal — urutan persis file JS.
const STRIP_RULES: &[StripRule] = &[
    // All Claude models: temperature deprecated/rejected upstream (Anthropic 400). #1748
    StripRule {
        provider: None,
        matches: match_claude,
        drop: &["temperature"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // GitHub Copilot gpt-5.4: temperature unsupported.
    StripRule {
        provider: Some("github"),
        matches: match_gpt_54,
        drop: &["temperature"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // GitHub Copilot Claude (except opus/sonnet 4.6): thinking + reasoning_effort rejected. #713
    StripRule {
        provider: Some("github"),
        matches: match_github_claude,
        drop: &["thinking", "reasoning_effort"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // Cloudflare Workers AI: content must be plain string, rejects OpenAI content-part array (#1926)
    StripRule {
        provider: Some("cloudflare-ai"),
        matches: match_always,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: true,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    StripRule {
        provider: Some("volcengine-ark"),
        matches: match_glm5,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: true,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // VolcEngine Ark caps the Kimi family at max_tokens <= 32768, but the model's
    // advertised ceiling is far higher (Kimi-K2.7-Code resolves to maxOutput 262144),
    // so clampToModelMaxOutput alone leaves it uncapped and the request 400s with
    // "integer above maximum value, expected <= 32768". Pin an explicit endpoint cap;
    // min() with the model ceiling still applies if a variant's own limit is lower.
    StripRule {
        provider: Some("volcengine-ark"),
        matches: match_kimi,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: true,
        max_output_cap: Some(32768),
        coerce_tool_schema_numbers: false,
    },
    // Strict OpenAI-compatible validators reject unknown assistant-message fields.
    // Clients that talk to reasoning models (e.g. Hermes) echo the prior turn's
    // reasoning back on every assistant message; Groq answers 400 and Mistral 422
    // ("extra_forbidden") on it, which knocks these providers out of every
    // multi-turn combo. Providers that *require* the field (DeepSeek, Kimi) are
    // handled by reasoningContentInjector and are not listed here.
    StripRule {
        provider: Some("groq"),
        matches: match_always,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &["reasoning_content", "reasoning", "reasoning_details"],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    StripRule {
        provider: Some("mistral"),
        matches: match_always,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &["reasoning_content", "reasoning", "reasoning_details"],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    StripRule {
        provider: Some("cerebras"),
        matches: match_always,
        drop: &[],
        rename_params: &[],
        drop_message_fields: &["reasoning_content", "reasoning", "reasoning_details"],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // NVIDIA NIM treats `reasoning` and `reasoning_content` as aliases for one
    // field; sending both makes its deserializer report a duplicate field. Keep
    // the OpenAI canonical spelling on assistant history.
    // Also strip unsupported client metadata, Anthropic beta, thinking budget, and OpenAI extra params.
    StripRule {
        provider: Some("nvidia"),
        matches: match_always,
        drop: &[
            "client_metadata",
            "prompt_cache_key",
            "service_tier",
            "anthropic_beta",
            "thinking_budget",
            "user_id",
            "custom_field",
        ],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[("reasoning", "reasoning_content")],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: true,
    },
    // NIM answers 422 "input rejected by content safety screening" for the
    // `thinking` object on minimax — the message blames the content, the actual
    // cause is the param; glm/step accept it. Verified against NIM 2026-11-30.
    StripRule {
        provider: Some("nvidia"),
        matches: match_nvidia_minimax,
        drop: &["thinking"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // OpenCode Go's relay rejects `response_format` for its deepseek family with HTTP
    // 400 — both json_schema and json_object — while glm / kimi / mimo / minimax /
    // qwen / grok / gpt on the same relay accept it. The rejection body is either a
    // bare model echo (`{"model":"deepseek-v4.1-flash"}`, which names neither the
    // field nor the reason) or "This response_format type is unavailable now", so a
    // client cannot classify it and keeps re-sending the field. Measured 2026-10-13
    // against /inference/go/openai/v1/chat/completions with one key: 12/12 structured calls 400,
    // 4/4 identical calls without the field 200.
    StripRule {
        provider: Some("opencode-go"),
        matches: match_opencode_deepseek,
        drop: &["response_format"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // The OpenCode Go upstream rejects stop sequences for Muse Ember 1.1 Free.
    StripRule {
        provider: Some("opencode-go"),
        matches: match_muse_ember,
        drop: &["stop"],
        rename_params: &[],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
    // Current OpenAI models (gpt-5.x / gpt-6.x) reject `max_tokens` with HTTP 400
    // ("Use 'max_completion_tokens' instead"). Clients send `max_tokens`, so rename it.
    StripRule {
        provider: Some("openai"),
        matches: match_always,
        drop: &[],
        rename_params: &[("max_tokens", "max_completion_tokens")],
        drop_message_fields: &[],
        rename_message_fields: &[],
        flatten_content: false,
        clamp_to_model_max_output: false,
        max_output_cap: None,
        coerce_tool_schema_numbers: false,
    },
];

fn clamp_number(body: &mut Map<String, Value>, key: &str, ceiling: f64) {
    let Some(v) = body.get(key) else { return };
    let Some(n) = v.as_f64() else { return };
    if n.is_finite() && n > ceiling {
        // Ceiling token selalu integer di JS (maxOutput/maxOutputCap);
        // tulis sebagai integer agar serialisasi persis (`32768`, bukan
        // `32768.0`) — `Number::from_f64(32768.0)` menghasilkan bentuk float.
        let within_i64 = ceiling.abs() < 9_007_199_254_740_992.0f64;
        let value = if ceiling.is_finite() && ceiling == ceiling.trunc() && within_i64 {
            Value::from(ceiling as i64)
        } else {
            serde_json::Number::from_f64(ceiling).map(Value::Number).unwrap_or(Value::Null)
        };
        body.insert(key.to_string(), value);
    }
}

/// `coerceSchemaNumbers(node)` (paramSupport.js asal) —
/// NIM answers tool schemas whose numeric constraints arrive as strings
/// ("maxItems": "12") with HTTP 200 and a completely empty completion — no
/// content, no tool_calls — instead of a validation error. Coerce them back to
/// numbers. exclusiveMinimum/exclusiveMaximum stay untouched: booleans in
/// draft-04, numbers in draft-06+, and coercing a boolean would make it 0/1.
fn coerce_schema_numbers(node: &mut Value) {
    match node {
        Value::Array(items) => {
            for item in items {
                coerce_schema_numbers(item);
            }
        }
        Value::Object(_) => {
            // `Object.keys(node)` snapshot semantics: keys are enumerated
            // first, then each value is coerced and recursed into — a key
            // inserted during recursion is never visited (JS sama).
            let keys: Vec<String> = node.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            for key in &keys {
                if is_numeric_schema_keyword(key) {
                    if let Some(obj) = node.as_object_mut() {
                        if let Some(v) = obj.get_mut(key) {
                            if let Value::String(s) = v {
                                if !s.trim().is_empty() {
                                    if let Some(n) = parse_js_number(s) {
                                        if n.is_finite() {
                                            *v = number_value(n);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(obj) = node.as_object_mut() {
                    if let Some(child) = obj.get_mut(key) {
                        coerce_schema_numbers(child);
                    }
                }
            }
        }
        _ => {}
    }
}

fn is_numeric_schema_keyword(key: &str) -> bool {
    // /^(min|max)(imum|Length|Items|Properties)$|^multipleOf$/
    if key == "multipleOf" {
        return true;
    }
    for prefix in ["min", "max"] {
        if let Some(rest) = key.strip_prefix(prefix) {
            if matches!(rest, "imum" | "Length" | "Items" | "Properties") {
                return true;
            }
        }
    }
    false
}

/// `Number(value)` JS untuk string: trim, lalu parse desimal/eksponen/hex/
/// binari/oktal/`Infinity`; string kosong -> 0 (JS) tetapi pemanggil hanya
/// memanggil untuk string non-kosong setelah trim. `NaN` -> `None`.
fn parse_js_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    if t == "Infinity" || t == "+Infinity" {
        return Some(f64::INFINITY);
    }
    if t == "-Infinity" {
        return Some(f64::NEG_INFINITY);
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).ok().map(|n| n as f64);
    }
    if let Some(bin) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        return i64::from_str_radix(bin, 2).ok().map(|n| n as f64);
    }
    if let Some(oct) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        return i64::from_str_radix(oct, 8).ok().map(|n| n as f64);
    }
    t.parse::<f64>().ok()
}

fn number_value(n: f64) -> Value {
    if n.is_finite() {
        if n == n.trunc() && n.abs() < 9_007_199_254_740_992.0 {
            return Value::from(n as i64);
        }
        if let Some(num) = serde_json::Number::from_f64(n) {
            return Value::Number(num);
        }
    }
    Value::Null
}

/// `stripUnsupportedParams(provider, model, body)` — Remove unsupported
/// params from body in place; returns body.
///
/// Perbedaan yang dipaksa bahasa: guard JS `!model` menelan `""`/`null`/
/// `undefined`; di Rust `model: Option<&str>` dengan `None` atau `Some("")`
/// keduanya no-op. `provider: Option<&str>` — JS membandingkan
/// `rule.provider !== provider` strict; `None` tidak pernah cocok dengan
/// rule ber-provider (sama: `undefined !== "groq"`).
pub fn strip_unsupported_params(provider: Option<&str>, model: Option<&str>, body: &mut Value) {
    let Some(model) = model.filter(|m| !m.is_empty()) else { return };
    let Some(obj) = body.as_object_mut() else { return };
    for rule in STRIP_RULES {
        if let Some(p) = rule.provider {
            if provider != Some(p) {
                continue;
            }
        }
        if !(rule.matches)(model) {
            continue;
        }
        // Rename params (keeps an explicit target value if the client already sent one).
        for (from, to) in rule.rename_params {
            if !obj.contains_key(*from) {
                continue;
            }
            if !obj.contains_key(*to) {
                let v = obj.remove(*from).unwrap_or(Value::Null);
                obj.insert(to.to_string(), v);
            } else {
                obj.remove(*from);
            }
        }
        for key in rule.drop {
            if obj.contains_key(*key) {
                obj.remove(*key);
            }
        }
        // Normalize and drop assistant-message fields (clients replay reasoning here).
        if (!rule.rename_message_fields.is_empty() || !rule.drop_message_fields.is_empty())
            && obj.get("messages").is_some_and(|m| m.is_array())
        {
            if let Some(messages) = obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                for msg in messages.iter_mut() {
                    if msg.get("role").and_then(|r| r.as_str()) != Some("assistant") {
                        continue;
                    }
                    let Some(mobj) = msg.as_object_mut() else { continue };
                    for (from, to) in rule.rename_message_fields {
                        if !mobj.contains_key(*from) {
                            continue;
                        }
                        let existing_is_blank = match mobj.get(*to) {
                            None | Some(Value::Null) => true,
                            Some(Value::String(s)) => s.trim().is_empty(),
                            Some(_) => false,
                        };
                        if existing_is_blank {
                            let v = mobj.remove(*from).unwrap_or(Value::Null);
                            mobj.insert(to.to_string(), v);
                        } else {
                            mobj.remove(*from);
                        }
                    }
                    for key in rule.drop_message_fields {
                        if mobj.contains_key(*key) {
                            mobj.remove(*key);
                        }
                    }
                }
            }
        }
        // CF Workers AI oneOf root schema only accepts content as plain string (#1926)
        if rule.flatten_content && obj.get("messages").is_some_and(|m| m.is_array()) {
            if let Some(messages) = obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                for msg in messages.iter_mut() {
                    let is_array = msg.get("content").is_some_and(|c| c.is_array());
                    if !is_array {
                        continue;
                    }
                    if let Some(mobj) = msg.as_object_mut() {
                        if let Some(parts) = mobj.get("content").and_then(|c| c.as_array()) {
                            let mut joined = String::new();
                            for b in parts {
                                if b.get("type").and_then(|t| t.as_str()) == Some("text") {
                                    if let Some(text) = b.get("text").and_then(|t| t.as_str()) {
                                        joined.push_str(text);
                                    }
                                }
                            }
                            mobj.insert("content".to_string(), Value::String(joined));
                        }
                    }
                }
            }
        }
        if rule.clamp_to_model_max_output || rule.max_output_cap.is_some() {
            // ponytail: `getCapabilitiesForModel(provider, model).maxOutput`
            // JS — di 9router-rs capabilities sudah terport
            // (`crate::providers_capabilities::get_capabilities_for_model`),
            // dipakai apa adanya. `maxOutput` JS selalu number finite di
            // tabel asal; di Rust `i64` -> `f64` untuk clamp (presisi uap
            // untuk nilai > 2^53 tidak relevan untuk ceiling token).
            let model_ceiling =
                crate::providers_capabilities::get_capabilities_for_model(provider, model).max_output as f64;
            let mut candidates: Vec<f64> = Vec::new();
            if rule.clamp_to_model_max_output && model_ceiling.is_finite() && model_ceiling > 0.0 {
                candidates.push(model_ceiling);
            }
            if let Some(cap) = rule.max_output_cap {
                let cap_f = cap as f64;
                if cap_f.is_finite() && cap_f > 0.0 {
                    candidates.push(cap_f);
                }
            }
            if !candidates.is_empty() {
                let ceiling = candidates.into_iter().fold(f64::INFINITY, f64::min);
                clamp_number(obj, "max_tokens", ceiling);
                clamp_number(obj, "max_completion_tokens", ceiling);
                clamp_number(obj, "max_output_tokens", ceiling);
            }
        }
        if rule.coerce_tool_schema_numbers && obj.get("tools").is_some_and(|t| t.is_array()) {
            if let Some(tools) = obj.get_mut("tools") {
                coerce_schema_numbers(tools);
            }
        }
    }
}
