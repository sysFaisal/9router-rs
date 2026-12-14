//! Port dari 9router `open-sse/utils/sse.js` (14 baris).
//!
//! - `sseChunk(data)` = `` `data: ${JSON.stringify(data)}\n\n` `` persis.
//! - `chatChunkSse({id, created, model, delta, finishReason})` membangun
//!   frame `chat.completion.chunk` dengan urutan key persis asal:
//!   `id, object, created, model, choices` (komentar di JS asal).
//!
//! ponytail (dipaksa bahasa): `serde_json::Map` tanpa feature
//! `preserve_order` adalah BTreeMap (key terurut abjad) sehingga
//! `serde_json::to_string` dari `Value::Object` TIDAK bisa menjamin urutan
//! key asal. Karena spec mewajibkan urutan key `chatChunkSse` persis,
//! frame dibangun sebagai string manual: tiap value di-serialize terpisah
//! dengan `serde_json::to_string` (escaping string JSON identik dengan
//! `JSON.stringify` untuk string/number/null/bool/object bersarang yang
//! valid), lalu digabung dengan urutan key asal. Upgrade path: aktifkan
//! feature `preserve_order` pada `serde_json` lalu bangun Value biasa.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `sseChunk(data)` — `data: ${JSON.stringify(data)}\n\n` persis asal.
pub fn sse_chunk(data: &JsonValue) -> String {
    format!("data: {}\n\n", serde_json::to_string(data).unwrap_or_default())
}

/// `chatChunkSse({ id, created, model, delta, finishReason = null })`.
///
/// Urutan key persis asal: `id, object, created, model, choices`. Choice
/// tunggal: `{ index: 0, delta, finish_reason }` — juga persis asal (tanpa
/// `logprobs`, berbeda dari chunk yang dibangun executor perplexity-web
/// sendiri yang menyertakan `system_fingerprint` + `logprobs`).
pub fn chat_chunk_sse(
    id: &JsonValue,
    created: &JsonValue,
    model: &JsonValue,
    delta: &JsonValue,
    finish_reason: Option<&JsonValue>,
) -> String {
    let finish = finish_reason.cloned().unwrap_or(JsonValue::Null);
    let frame = json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
    });
    frame_to_sse_ordered(&frame)
}

/// Bangun frame `chatChunkSse` sebagai string dengan urutan key asal
/// (lihat catatan ponytail di header modul).
fn frame_to_sse_ordered(frame: &JsonValue) -> String {
    let get = |k: &str| frame.get(k).cloned().unwrap_or(JsonValue::Null);
    let ser = |v: &JsonValue| serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
    let choices = get("choices");
    let choices_str = match choices.as_array() {
        Some(arr) => {
            let items: Vec<String> = arr
                .iter()
                .map(|c| {
                    let delta = c.get("delta").cloned().unwrap_or(JsonValue::Null);
                    let finish = c.get("finish_reason").cloned().unwrap_or(JsonValue::Null);
                    format!(
                        "{{\"index\":0,\"delta\":{},\"finish_reason\":{}}}",
                        ser(&delta),
                        ser(&finish)
                    )
                })
                .collect();
            format!("[{}]", items.join(","))
        }
        None => ser(&choices),
    };
    format!(
        "data: {{\"id\":{},\"object\":{},\"created\":{},\"model\":{},\"choices\":{}}}\n\n",
        ser(&get("id")),
        ser(&get("object")),
        ser(&get("created")),
        ser(&get("model")),
        choices_str
    )
}

pub fn module_name() -> &'static str {
    "open-sse/utils/sse.js"
}
