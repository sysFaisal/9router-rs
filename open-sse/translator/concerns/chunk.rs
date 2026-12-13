//! Port dari 9router `open-sse/translator/concerns/chunk.js`.
//! `buildChunk` — Build OpenAI chat.completion.chunk. Caller supplies
//! id/created/model so each translator keeps its exact id-generation +
//! created semantics (no Date.now here).
//! Mapping nama JS->Rust: `buildChunk` -> `build_chunk`.

use serde_json::{Map, Value};

/// `buildChunk({ id, created, model }, delta, finishReason = null)` -->
/// `build_chunk(id, created, model, delta, finish_reason)`.
/// `finish_reason: None` mewakili default JS `null`.
pub fn build_chunk(
    id: &Value,
    created: &Value,
    model: &Value,
    delta: Value,
    finish_reason: Option<&Value>,
) -> Value {
    let mut choice = Map::new();
    choice.insert("index".to_string(), Value::from(0));
    choice.insert("delta".to_string(), delta);
    choice.insert(
        "finish_reason".to_string(),
        finish_reason.cloned().unwrap_or(Value::Null),
    );
    let mut chunk = Map::new();
    chunk.insert("id".to_string(), id.clone());
    chunk.insert(
        "object".to_string(),
        Value::from("chat.completion.chunk"),
    );
    chunk.insert("created".to_string(), created.clone());
    chunk.insert("model".to_string(), model.clone());
    chunk.insert(
        "choices".to_string(),
        Value::Array(vec![Value::Object(choice)]),
    );
    Value::Object(chunk)
}
