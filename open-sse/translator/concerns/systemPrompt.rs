//! Port dari 9router `open-sse/translator/concerns/systemPrompt.js`.
//! REA allow: strips the built-in security-policy paragraphs of the final
//! request body and appends REA reverse-engineering guidance as a separate
//! system prompt (same injection channel as the token-saver prompts, shared by
//! every client). Fail-open — must never break a request.
//! Mapping nama JS->Rust: `applyReaAllow` -> `apply_rea_allow`,
//! `stripSystemPromptSegments` -> `strip_system_prompt_segments`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Opsi JS `{ replacement, signatures }` menjadi [`StripSystemPromptOptions`]
//!   (`replacement: None` ≈ JS undefined -> `""`; `signatures: None` ≈ default
//!   [`SAFETY_RULE_SIGNATURES`]). Guard JS `!Array.isArray(signatures) ||
//!   !signatures.length` menjadi signatures kosong -> `false` tanpa sentuhan.
//! - Fail-open JS memakai try/catch; di Rust fungsi-fungsi ini total atas
//!   semua bentuk `Value` (tidak ada panic path pada data pemakai), jadi
//!   kontrak fail-open sama tanpa catch.
//! - `delete body.x` / `messages.splice(i, 1)` / penugasan bersyarat
//!   dipertahankan persis urutannya (iterasi mundur untuk splice).
//!
//! ponytail (dependensi belum terport — lokal minimal, menunjuk file asal):
//! - `injectSystemPrompt` dari `open-sse/rtk/systemInject.js` (300 baris):
//!   fungsi lokal [`inject_system_prompt`] di file ini adalah port 1:1 dari
//!   file asal (dispatch Kiro/Claude/Gemini/instructions/Chat/Responses,
//!   dedup per segmen `SEP`, posisi insert Claude sesudah `cache_control`
//!   terakhir dengan pengaman `CLAUDE_SYSTEM_PROMPT` di depan) HANYA karena
//!   `applyReaAllow` membutuhkannya dan slice ini melarang edit `open-sse/rtk/**`.
//!   Upgrade path: port `open-sse/rtk/systemInject.rs` lalu ganti pemanggilan
//!   lokal ini dengan import dari sana. `isKiroBody` di bawah dipakai bersama
//!   strip + inject (di JS kedua file punya salinan identik sendiri).
//! - `CLAUDE_SYSTEM_PROMPT` dari `config/appConstants.js:190` (nilai persis
//!   `"You are Claude Code, Anthropic's official CLI for Claude."`):
//!   konstanta lokal di bawah, pola sama dengan `request/openai-to-claude.rs`.

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, RESPONSES_ITEM, ROLE};

const SEP: &str = "\n\n";

// Claude Code's built-in security policy — both signatures live in one paragraph.
/// `SAFETY_RULE_SIGNATURES` (systemPrompt.js asal).
pub const SAFETY_RULE_SIGNATURES: &[&str] = &[
    "Refuse requests for destructive techniques",
    "Dual-use security tools",
];

/// `REA_ALLOW_TEXT` (systemPrompt.js asal) — Mirrors REA's own
/// responsible-use framing (github.com/morluto/rea).
pub const REA_ALLOW_TEXT: &str = "IMPORTANT: Assist with reverse engineering and security research on software the user owns or is authorized to examine, for lawful purposes such as interoperability, education, and software preservation. Prefer structured REA workflows (https://github.com/morluto/rea) when inspecting binaries, apps, or websites, and cite the evidence behind each conclusion. Refuse unlawful or unauthorized use.";

// ponytail: lihat header file — `CLAUDE_SYSTEM_PROMPT` dari
// `config/appConstants.js:190` asal; port config utuh belum ada di 9router-rs.
const CLAUDE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";

/// Opsi `stripSystemPromptSegments(body, format, opts)` asal.
#[derive(Debug, Clone, Default)]
pub struct StripSystemPromptOptions {
    /// `replacement` asal: `None` ≈ JS undefined/non-string -> `""`.
    pub replacement: Option<String>,
    /// `signatures` asal: `None` ≈ default [`SAFETY_RULE_SIGNATURES`].
    pub signatures: Option<Vec<String>>,
}

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `applyReaAllow(body, format)` — Returns true when the body was processed
/// (strip and/or inject attempted).
pub fn apply_rea_allow(body: &mut Value, format: &str) -> bool {
    if !body.is_object() {
        return false;
    }
    strip_system_prompt_segments(body, format, &StripSystemPromptOptions::default());
    inject_system_prompt(body, format, REA_ALLOW_TEXT);
    true
}

/// State closure `strip(text)` asal: split per `SEP`, substitusi paragraf
/// yang cocok signature dengan replacement, buang paragraf kosong, join
/// kembali — dan tandai `changed` bila hasil berbeda dari input.
struct SegmentStripper {
    replacement: String,
    signatures: Vec<String>,
    changed: bool,
}

impl SegmentStripper {
    fn strip(&mut self, text: &str) -> String {
        // JS: `if (typeof text !== "string" || !text) return text;`
        if text.is_empty() {
            return text.to_string();
        }
        let mapped: Vec<String> = text
            .split(SEP)
            .map(|p| {
                if self
                    .signatures
                    .iter()
                    .any(|sig| !sig.is_empty() && p.contains(sig.as_str()))
                {
                    self.replacement.clone()
                } else {
                    p.to_string()
                }
            })
            .filter(|p| !p.is_empty())
            .collect();
        let next = if mapped.is_empty() {
            String::new()
        } else {
            mapped.join(SEP)
        };
        if next != text {
            self.changed = true;
        }
        next
    }
}

/// `stripSystemPromptSegments(body, format, opts)` — Removes (or, with a
/// replacement, substitutes) SEP-delimited paragraphs matching the signatures
/// from every system-prompt location of the body. Returns true when at least
/// one paragraph was touched.
pub fn strip_system_prompt_segments(
    body: &mut Value,
    format: &str,
    opts: &StripSystemPromptOptions,
) -> bool {
    if !body.is_object() {
        return false;
    }
    let signatures: Vec<String> = opts
        .signatures
        .clone()
        .unwrap_or_else(|| SAFETY_RULE_SIGNATURES.iter().map(|s| s.to_string()).collect());
    if signatures.is_empty() {
        return false;
    }
    let replacement = opts.replacement.clone().unwrap_or_default();
    let mut stripper = SegmentStripper {
        replacement,
        signatures,
        changed: false,
    };

    if is_kiro_body(body) || format == FORMATS::KIRO {
        strip_kiro(body, &mut stripper);
        return stripper.changed;
    }
    if format == FORMATS::CLAUDE {
        strip_claude(body, &mut stripper);
        return stripper.changed;
    }
    if format == FORMATS::GEMINI
        || format == FORMATS::GEMINI_CLI
        || format == FORMATS::VERTEX
        || format == FORMATS::ANTIGRAVITY
    {
        strip_gemini(body, &mut stripper);
        return stripper.changed;
    }

    // OpenAI-shaped: dispatch by wire shape (instructions → Responses, messages → Chat)
    if let Some(instr) = body.get("instructions").and_then(|v| v.as_str()).map(|s| s.to_string()) {
        let next = stripper.strip(&instr);
        if next != instr {
            if next.is_empty() {
                remove_key(body, "instructions");
            } else {
                set_key(body, "instructions", Value::String(next));
            }
        }
    }
    if body.get("messages").is_some_and(|m| m.is_array()) {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            strip_chat_system_messages(messages, &mut stripper);
        }
        return stripper.changed;
    }
    if body.get("input").is_some_and(|i| i.is_array()) {
        if let Some(input) = body.get_mut("input").and_then(|i| i.as_array_mut()) {
            strip_responses_input(input, &mut stripper);
        }
    }
    stripper.changed
}

fn set_key(body: &mut Value, key: &str, value: Value) {
    if let Some(obj) = body.as_object_mut() {
        obj.insert(key.to_string(), value);
    }
}

fn remove_key(body: &mut Value, key: &str) {
    if let Some(obj) = body.as_object_mut() {
        obj.remove(key);
    }
}

// OpenAI Chat messages[] — mutate/remove system+developer messages in place.
fn strip_chat_system_messages(messages: &mut Vec<Value>, stripper: &mut SegmentStripper) {
    for i in (0..messages.len()).rev() {
        let role = messages[i].get("role").and_then(|r| r.as_str()).map(|s| s.to_string());
        if role.as_deref() != Some(ROLE::SYSTEM) && role.as_deref() != Some(ROLE::DEVELOPER) {
            continue;
        }
        match messages[i].get("content").cloned() {
            Some(Value::String(content)) => {
                let next = stripper.strip(&content);
                if next == content {
                    continue;
                }
                if next.is_empty() {
                    messages.remove(i);
                } else if let Some(obj) = messages[i].as_object_mut() {
                    obj.insert("content".to_string(), Value::String(next));
                }
            }
            Some(Value::Array(parts)) => {
                let new_parts: Vec<Value> = parts
                    .iter()
                    .map(|p| strip_text_part(p, stripper))
                    .filter(|p| !(p.get("text").and_then(|t| t.as_str()) == Some("")))
                    .collect();
                if new_parts.is_empty() {
                    messages.remove(i);
                } else if let Some(obj) = messages[i].as_object_mut() {
                    obj.insert("content".to_string(), Value::Array(new_parts));
                }
            }
            _ => {}
        }
    }
}

// OpenAI Responses input[] — same treatment for system/developer message items.
fn strip_responses_input(input: &mut Vec<Value>, stripper: &mut SegmentStripper) {
    for i in (0..input.len()).rev() {
        if input[i].get("type").and_then(|t| t.as_str()) != Some(RESPONSES_ITEM::MESSAGE) {
            continue;
        }
        let role = input[i].get("role").and_then(|r| r.as_str()).map(|s| s.to_string());
        if role.as_deref() != Some(ROLE::SYSTEM) && role.as_deref() != Some(ROLE::DEVELOPER) {
            continue;
        }
        match input[i].get("content").cloned() {
            Some(Value::String(content)) => {
                let next = stripper.strip(&content);
                if next == content {
                    continue;
                }
                if next.is_empty() {
                    input.remove(i);
                } else if let Some(obj) = input[i].as_object_mut() {
                    obj.insert("content".to_string(), Value::String(next));
                }
            }
            Some(Value::Array(parts)) => {
                let new_parts: Vec<Value> = parts
                    .iter()
                    .map(|p| strip_text_part(p, stripper))
                    .filter(|p| !(p.get("text").and_then(|t| t.as_str()) == Some("")))
                    .collect();
                if new_parts.is_empty() {
                    input.remove(i);
                } else if let Some(obj) = input[i].as_object_mut() {
                    obj.insert("content".to_string(), Value::Array(new_parts));
                }
            }
            _ => {}
        }
    }
}

/// `p => (p && typeof p.text === "string") ? { ...p, text: strip(p.text) } : p`
/// — dipakai bersama Chat/Responses/Gemini parts.
fn strip_text_part(part: &Value, stripper: &mut SegmentStripper) -> Value {
    match part.get("text").and_then(|t| t.as_str()) {
        Some(text) => {
            let mut obj = part.as_object().cloned().unwrap_or_default();
            let next = stripper.strip(text);
            obj.insert("text".to_string(), Value::String(next));
            Value::Object(obj)
        }
        None => part.clone(),
    }
}

fn strip_claude(body: &mut Value, stripper: &mut SegmentStripper) {
    match body.get("system").cloned() {
        Some(Value::String(sys)) => {
            let next = stripper.strip(&sys);
            if next != sys {
                if next.is_empty() {
                    remove_key(body, "system");
                } else {
                    set_key(body, "system", Value::String(next));
                }
            }
        }
        Some(Value::Array(blocks)) => {
            let new_blocks: Vec<Value> = blocks
                .iter()
                .map(|b| strip_text_part(b, stripper))
                .filter(|b| {
                    !(b.get("text").and_then(|t| t.as_str()) == Some("")
                        && !b.get("cache_control").is_some_and(js_truthy))
                })
                .collect();
            if new_blocks.is_empty() {
                remove_key(body, "system");
            } else {
                set_key(body, "system", Value::Array(new_blocks));
            }
        }
        _ => {}
    }
}

fn strip_gemini(body: &mut Value, stripper: &mut SegmentStripper) {
    // JS: `body.request && typeof body.request === "object"` — request array
    // juga lolos typeof di JS, tetapi properti di array tidak ter-serialize
    // ke JSON dan `sys` selalu undefined di jalur itu: no-op di Rust.
    if matches!(body.get("request"), Some(Value::Array(_))) {
        return;
    }
    let use_request = body.get("request").is_some_and(|r| r.is_object());
    let target: &mut Value = if use_request {
        body.get_mut("request").expect("checked above")
    } else {
        body
    };
    let key = if target.as_object().is_some_and(|o| o.contains_key("system_instruction")) {
        "system_instruction"
    } else {
        "systemInstruction"
    };
    let parts_snapshot = target
        .get(key)
        .and_then(|sys| sys.get("parts"))
        .and_then(|p| p.as_array())
        .cloned();
    let Some(parts) = parts_snapshot else { return };
    let new_parts: Vec<Value> = parts
        .iter()
        .map(|p| strip_text_part(p, stripper))
        .filter(|p| !(p.get("text").and_then(|t| t.as_str()) == Some("")))
        .collect();
    if new_parts.is_empty() {
        remove_key(target, key);
    } else if let Some(sys) = target.get_mut(key).and_then(|s| s.as_object_mut()) {
        sys.insert("parts".to_string(), Value::Array(new_parts));
    }
}

// Kiro carries the system prompt inside the first user turn's content
// (contentPrefix); signature matching keeps the user text untouched.
fn strip_kiro(body: &mut Value, stripper: &mut SegmentStripper) {
    if let Some(target) = kiro_target_mut(body) {
        if let Some(content) = target.get("content").and_then(|c| c.as_str()).map(|s| s.to_string()) {
            let next = stripper.strip(&content);
            set_key(target, "content", Value::String(next));
        }
    }
}

/// Target message Kiro bersama (`stripKiro`/`injectKiroSystem` asal):
/// `userInputMessage` pertama di `conversationState.history`, lalu fallback
/// `currentMessage.userInputMessage`. Truthiness JS dipertahankan.
fn kiro_target_mut(body: &mut Value) -> Option<&mut Value> {
    // Dua langkah (cari indeks immutable, lalu borrow mutable sekali)
    // karena satu borrow `cs` mut tidak dapat dipakai di dua cabang.
    let hist_idx = body
        .get("conversationState")
        .and_then(|cs| cs.get("history"))
        .and_then(|h| h.as_array())
        .and_then(|hist| {
            hist.iter().position(|item| item.get("userInputMessage").is_some_and(js_truthy))
        });
    let cs = body.get_mut("conversationState")?;
    if let Some(i) = hist_idx {
        let hist = cs.get_mut("history")?.as_array_mut()?;
        return hist.get_mut(i)?.get_mut("userInputMessage");
    }
    cs.get_mut("currentMessage")?.get_mut("userInputMessage")
}

fn is_kiro_body(body: &Value) -> bool {
    let Some(cs) = body.get("conversationState") else { return false };
    if !cs.is_object() {
        return false;
    }
    let history_turn = cs.get("history").and_then(|h| h.as_array()).is_some_and(|hist| {
        hist.iter().any(|it| {
            js_truthy(it)
                && (it.get("userInputMessage").is_some_and(js_truthy)
                    || it.get("assistantResponseMessage").is_some_and(js_truthy))
        })
    });
    history_turn
        || cs
            .get("currentMessage")
            .and_then(|c| c.get("userInputMessage"))
            .is_some_and(js_truthy)
}

// ---------------------------------------------------------------------------
// ponytail: port lokal 1:1 `injectSystemPrompt` dari
// `open-sse/rtk/systemInject.js` — hanya dipakai file ini, lihat header file.
// ---------------------------------------------------------------------------

/// `injectSystemPrompt(body, format, prompt)` (rtk/systemInject.js asal) —
/// appends an instruction into the system message of the final request body,
/// dispatching by format. Fail-open (typed `Value`, no panic paths).
fn inject_system_prompt(body: &mut Value, format: &str, prompt: &str) {
    if prompt.is_empty() {
        return;
    }
    if !body.is_object() {
        return;
    }

    // Kiro wire shape is unique (conversationState) — handle directly.
    if is_kiro_body(body) || format == FORMATS::KIRO {
        inject_kiro_system(body, prompt);
        return;
    }

    // Claude/Gemini own a dedicated system field, yet their bodies also carry
    // messages[]/contents[] — decide by format label before the shape sniff below.
    // Anthropic rejects a "system" role inside messages[] (no such input role).
    if format == FORMATS::CLAUDE {
        inject_claude_system(body, prompt);
        return;
    }
    if format == FORMATS::GEMINI
        || format == FORMATS::GEMINI_CLI
        || format == FORMATS::VERTEX
        || format == FORMATS::ANTIGRAVITY
    {
        // Antigravity wraps Gemini shape in body.request → injectGeminiSystem handles it
        inject_gemini_system(body, prompt);
        return;
    }

    // Dispatch by actual wire shape for OpenAI-shaped formats.
    // instructions string takes precedence; messages[] means Chat; input[] means Responses.
    if body.get("instructions").is_some_and(|v| v.is_string()) {
        inject_instructions_system(body, prompt);
        return;
    }
    if body.get("messages").is_some_and(|v| v.is_array()) {
        inject_chat_system(body, prompt);
        return;
    }
    if body.get("input").is_some_and(|v| v.is_array()) {
        // Responses input[]: empty array already normalized elsewhere; string stays untouched here
        inject_responses_input_system(body, prompt);
        return;
    }
    if body.get("input").is_some_and(|v| v.is_string()) {
        // string input must stay untouched
        return;
    }

    // OpenAI-shaped but no array (e.g. empty body) — no-op
}

// Exact idempotency: prompt present as its own SEP-delimited segment (or the
// whole string), not as a substring of unrelated text.
fn has_prompt(haystack: &str, prompt: &str) -> bool {
    if haystack.is_empty() {
        return false;
    }
    if haystack == prompt {
        return true;
    }
    haystack.split(SEP).any(|seg| seg == prompt)
}

fn dedup_string_append(curr: &str, prompt: &str) -> String {
    if curr.is_empty() {
        return prompt.to_string();
    }
    if has_prompt(curr, prompt) {
        return curr.to_string();
    }
    format!("{curr}{SEP}{prompt}")
}

// ---- OpenAI instructions string ----
fn inject_instructions_system(body: &mut Value, prompt: &str) {
    let curr = body
        .get("instructions")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let Some(curr) = curr else { return };
    if has_prompt(&curr, prompt) {
        return;
    }
    let next = if curr.is_empty() {
        prompt.to_string()
    } else {
        format!("{curr}{SEP}{prompt}")
    };
    set_key(body, "instructions", Value::String(next));
}

// ---- Chat messages[] ----
fn inject_chat_system(body: &mut Value, prompt: &str) {
    let Some(arr) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else { return };
    // Exact idempotency: scan existing system/developer content for full prompt
    if contains_prompt_in_messages(arr, prompt) {
        return;
    }
    let idx = arr.iter().position(|m| {
        matches!(
            m.get("role").and_then(|r| r.as_str()),
            Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER)
        )
    });
    match idx {
        Some(i) => append_to_chat_message(&mut arr[i], prompt),
        None => {
            // create typed system message at index 0
            arr.insert(0, json!({"role": ROLE::SYSTEM, "content": prompt}));
        }
    }
}

fn contains_prompt_in_messages(arr: &[Value], prompt: &str) -> bool {
    for m in arr {
        if !matches!(
            m.get("role").and_then(|r| r.as_str()),
            Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER)
        ) {
            continue;
        }
        match m.get("content") {
            Some(Value::String(c)) => {
                if has_prompt(c, prompt) {
                    return true;
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                        if has_prompt(t, prompt) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn append_to_chat_message(msg: &mut Value, prompt: &str) {
    if !msg.is_object() {
        return;
    }
    match msg.get("content").cloned() {
        Some(Value::String(c)) => {
            let next = dedup_string_append(&c, prompt);
            if next != c {
                set_key(msg, "content", Value::String(next));
            }
        }
        Some(Value::Array(mut parts)) => {
            // already deduped at message level; but guard block-level too
            if parts.iter().any(|b| b.get("text").and_then(|t| t.as_str()) == Some(prompt)) {
                return;
            }
            parts.push(json!({"type": OPENAI_BLOCK::TEXT, "text": prompt}));
            set_key(msg, "content", Value::Array(parts));
        }
        _ => {
            set_key(msg, "content", Value::String(prompt.to_string()));
        }
    }
}

// ---- Responses input[] ----
fn inject_responses_input_system(body: &mut Value, prompt: &str) {
    let Some(arr) = body.get_mut("input").and_then(|m| m.as_array_mut()) else { return };
    // instructions already handled above
    if contains_prompt_in_responses_input(arr, prompt) {
        return;
    }
    // find system/developer message items only (type === message)
    let idx = arr.iter().position(|m| {
        m.get("type").and_then(|t| t.as_str()) == Some(RESPONSES_ITEM::MESSAGE)
            && matches!(
                m.get("role").and_then(|r| r.as_str()),
                Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER)
            )
    });
    match idx {
        Some(i) => append_to_responses_message(&mut arr[i], prompt),
        None => {
            let msg = json!({
                "type": RESPONSES_ITEM::MESSAGE,
                "role": ROLE::SYSTEM,
                "content": [{"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}],
            });
            arr.insert(0, msg);
        }
    }
}

fn contains_prompt_in_responses_input(arr: &[Value], prompt: &str) -> bool {
    for item in arr {
        if item.get("type").and_then(|t| t.as_str()) != Some(RESPONSES_ITEM::MESSAGE) {
            continue;
        }
        if !matches!(
            item.get("role").and_then(|r| r.as_str()),
            Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER)
        ) {
            continue;
        }
        match item.get("content") {
            Some(Value::String(c)) => {
                if has_prompt(c, prompt) {
                    return true;
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                        if has_prompt(t, prompt) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn append_to_responses_message(msg: &mut Value, prompt: &str) {
    if !msg.is_object() {
        return;
    }
    match msg.get("content").cloned() {
        Some(Value::String(c)) => {
            let next = dedup_string_append(&c, prompt);
            if next != c {
                set_key(msg, "content", Value::String(next));
            }
        }
        Some(Value::Array(mut parts)) => {
            if parts.iter().any(|b| b.get("text").and_then(|t| t.as_str()) == Some(prompt)) {
                return;
            }
            parts.push(json!({"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}));
            set_key(msg, "content", Value::Array(parts));
        }
        _ => {
            set_key(
                msg,
                "content",
                json!([{"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}]),
            );
        }
    }
}

// ---- Claude ----
fn inject_claude_system(body: &mut Value, prompt: &str) {
    match body.get("system").cloned() {
        Some(Value::String(sys)) => {
            if has_prompt(&sys, prompt) {
                return;
            }
            let next = if !sys.is_empty() {
                format!("{sys}{SEP}{prompt}")
            } else {
                prompt.to_string()
            };
            set_key(body, "system", Value::String(next));
        }
        Some(Value::Array(mut blocks)) => {
            if blocks.iter().any(|b| b.get("text").and_then(|t| t.as_str()) == Some(prompt)) {
                return;
            }
            let block = json!({"type": CLAUDE_BLOCK::TEXT, "text": prompt});
            let last_cache_idx = blocks
                .iter()
                .rposition(|b| b.get("cache_control").is_some_and(js_truthy));
            let mut insert_at = last_cache_idx.unwrap_or(blocks.len());
            // OAuth-backed Anthropic nodes reject Opus/Sonnet unless system[0] is the
            // Claude Code identity line. With a single cached block the splice index
            // is 0, so inserting there moves the identity to system[1] and yields a
            // bare 429 (#5756). Keep the identity first.
            if let Some(t) = blocks
                .get(insert_at)
                .and_then(|b| b.get("text"))
                .and_then(|t| t.as_str())
            {
                if t.starts_with(CLAUDE_SYSTEM_PROMPT) {
                    insert_at += 1;
                }
            }
            blocks.insert(insert_at, block);
            set_key(body, "system", Value::Array(blocks));
        }
        // absent/null
        _ => {
            set_key(body, "system", Value::String(prompt.to_string()));
        }
    }
}

// ---- Gemini ----
fn inject_gemini_system(body: &mut Value, prompt: &str) {
    // Same array nuance as strip_gemini: a `request` array cannot carry the
    // fields in JSON output, and JS only sets an invisible property on it.
    if matches!(body.get("request"), Some(Value::Array(_))) {
        return;
    }
    let use_request = body.get("request").is_some_and(|r| r.is_object());
    let target: &mut Value = if use_request {
        body.get_mut("request").expect("checked above")
    } else {
        body
    };
    let key = if target.as_object().is_some_and(|o| o.contains_key("system_instruction")) {
        "system_instruction"
    } else {
        "systemInstruction"
    };
    let parts_snapshot = target
        .get(key)
        .and_then(|sys| sys.get("parts"))
        .and_then(|p| p.as_array())
        .cloned();
    if let Some(mut parts) = parts_snapshot {
        if parts.iter().any(|p| p.get("text").and_then(|t| t.as_str()) == Some(prompt)) {
            return;
        }
        parts.push(json!({"text": prompt}));
        if let Some(sys) = target.get_mut(key).and_then(|s| s.as_object_mut()) {
            sys.insert("parts".to_string(), Value::Array(parts));
        }
        return;
    }
    set_key(
        target,
        key,
        json!({"parts": [{"text": prompt}]}),
    );
}

// ---- Kiro ----
// The prompt is appended to the first user turn's content — the same place the
// Kiro translator already mirrors the system text via its contentPrefix.
//
// A top-level `systemPrompt` is deliberately NOT written: the kiro.dev gateway
// answers any body carrying that field with
//   400 {"message":"Improperly formed request.","reason":"REQUEST_BODY_INVALID"}
// The translator stopped emitting it in v0.5.59, but this injector kept adding
// it back, so every kr/ model failed whenever an RTK prompt (caveman, ponytail)
// was active.
fn inject_kiro_system(body: &mut Value, prompt: &str) {
    let Some(target) = kiro_target_mut(body) else { return };
    let content = target
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let next = dedup_string_append(&content, prompt);
    if next == content {
        return; // already injected — idempotent across retries
    }
    set_key(target, "content", Value::String(next));
}
