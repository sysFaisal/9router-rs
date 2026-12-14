//! Port 1:1 dari 9router `open-sse/services/commandcodeModels.js` (54 baris).
//!
//! Mapping nama: `COMMANDCODE_MODELS_URL` tetap,
//! `parseCommandCodeModels -> parse_command_code_models`,
//! `resolveCommandCodeModels -> resolve_command_code_models`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Header transport dibaca dari registry `crate::registry["commandcode"]`
//!   (`transport.headers`, sumber asal `../providers/registry/commandcode.js`).
//! - `data?.data` / field model dibaca dari `serde_json::Value`;
//!   `model.maxOutputTokens ?? undefined` asal (field absen -> `undefined`,
//!   hilang dari JSON) dipetakan ke field yang hanya disisipkan bila ada.
//! - Parameter `fetchImpl = fetch` asal tidak dibawa (lihat header
//!   `desearch.rs`); fetch memakai reqwest langsung.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `COMMANDCODE_MODELS_URL` asal.
pub const COMMANDCODE_MODELS_URL: &str =
    "https://api.commandcode.ai/provider/v1/models?view=client";

/// `model.display?.label || model.name || model.id` asal (truthy JS).
fn truthy_str<'a>(v: Option<&'a JsonValue>) -> Option<&'a str> {
    v.and_then(JsonValue::as_str).filter(|s| !s.is_empty())
}

/// `parseCommandCodeModels(data)` asal. Mengembalikan array model terpetakan
/// (field `maxOutputTokens` hanya bila `model.maxOutputTokens` ada).
pub fn parse_command_code_models(data: Option<&JsonValue>) -> Vec<JsonValue> {
    let models = data
        .and_then(|d| d.get("data"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for model in &models {
        let id = match model.get("id").and_then(JsonValue::as_str) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        if model.get("hidden").and_then(JsonValue::as_bool) == Some(true) {
            continue;
        }
        let modalities = model
            .get("inputModalities")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let efforts = model
            .get("reasoningEfforts")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let name = truthy_str(model.get("display").and_then(|d| d.get("label")))
            .or_else(|| truthy_str(model.get("name")))
            .unwrap_or(id);
        let description = truthy_str(model.get("display").and_then(|d| d.get("description")))
            .map(|s| JsonValue::String(s.to_string()))
            .unwrap_or(JsonValue::Null);
        let mut m = json!({
            "id": id,
            "name": name,
            "description": description,
            "isVL": modalities.iter().any(|x| x.as_str() == Some("image")),
            "isReasoning": !efforts.is_empty(),
        });
        if let Some(ctx) = model.get("context_length") {
            m.as_object_mut()
                .expect("object")
                .insert("contextLength".to_string(), ctx.clone());
        } else {
            m.as_object_mut()
                .expect("object")
                .insert("contextLength".to_string(), JsonValue::Null);
        }
        if let Some(mot) = model.get("maxOutputTokens") {
            if !mot.is_null() {
                m.as_object_mut()
                    .expect("object")
                    .insert("maxOutputTokens".to_string(), mot.clone());
            }
        }
        out.push(m);
    }
    out
}

/// `resolveCommandCodeModels(fetchImpl)` asal: fetch katalog live; `None`
/// (asal `null`) bila endpoint tak terjangkau / non-2xx / kosong.
pub async fn resolve_command_code_models() -> Option<JsonValue> {
    let headers = crate::registry::by_id("commandcode")
        .and_then(|d| d.jget(&["transport", "headers"]))
        .and_then(|v| v.as_obj())
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (*k, s.to_string())))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let client = reqwest::Client::new();
    let mut request = client.get(COMMANDCODE_MODELS_URL);
    for (k, v) in headers {
        request = request.header(k, v);
    }
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let data: JsonValue = response.json().await.ok()?;
    let models = parse_command_code_models(Some(&data));
    if models.is_empty() {
        None
    } else {
        Some(json!({ "models": models }))
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/commandcodeModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_filters_hidden_and_missing_id() {
        let data = json!({
            "data": [
                {"id": "m1", "name": "N1", "context_length": 128000,
                 "inputModalities": ["image"], "reasoningEfforts": ["high"]},
                {"id": "m2", "hidden": true},
                {"name": "no-id"},
                {"id": "m3", "display": {"label": "L3", "description": "d3"}}
            ]
        });
        let models = parse_command_code_models(Some(&data));
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["id"], "m1");
        assert_eq!(models[0]["isVL"], true);
        assert_eq!(models[0]["isReasoning"], true);
        assert!(models[0].get("maxOutputTokens").is_none());
        assert_eq!(models[1]["name"], "L3");
        assert_eq!(models[1]["description"], "d3");
    }

    #[test]
    fn parse_non_array_data_is_empty() {
        assert!(parse_command_code_models(None).is_empty());
        assert!(parse_command_code_models(Some(&json!({"data": 5}))).is_empty());
    }
}
