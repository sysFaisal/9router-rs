//! Port 1:1 dari 9router `src/app/api/v1/models/info/route.js`.
//! `GET /v1/models/info?id={alias}/{modelId}[&kind=...]` — metadata satu model.
//!
//! ponytail: `lookup()` asal membaca `PROVIDER_MODELS[alias]` (alias transport);
//! registry port menyimpan models per provider id. Lookup dicoba pada provider
//! id hasil resolve alias, lalu provider id mentah — setara untuk data statis.
//! Bila alias adalah provider id itu sendiri, hasil identik dengan asal.

#![allow(dead_code)]

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// `KIND_ENDPOINT` (kind → path endpoint gateway).
const KIND_ENDPOINT: &[(&str, &str)] = &[
    ("llm", "/v1/chat/completions"),
    ("image", "/v1/images/generations"),
    ("tts", "/v1/audio/speech"),
    ("stt", "/v1/audio/transcriptions"),
    ("embedding", "/v1/embeddings"),
    ("imageToText", "/v1/chat/completions"),
    ("webSearch", "/v1/search"),
    ("webFetch", "/v1/fetch"),
];

/// `TTS_VOICES_API`.
const TTS_VOICES_API: &[&str] = &[
    "elevenlabs",
    "edge-tts",
    "deepgram",
    "inworld",
    "local-device",
];

/// Query params asal: `id`, `kind`.
#[derive(Debug, Deserialize)]
pub struct InfoParams {
    pub id: Option<String>,
    pub kind: Option<String>,
}

/// `getModelKind(m, "llm")` untuk model registry (kind || type || "llm").
fn registry_model_kind(model: &Value) -> String {
    model
        .get("kind")
        .and_then(Value::as_str)
        .or_else(|| model.get("type").and_then(Value::as_str))
        .unwrap_or("llm")
        .to_string()
}

/// Konversi registry Value statis ke serde_json::Value.
fn reg_value(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(n),
        crate::registry::Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(items) => Value::Array(items.iter().map(reg_value).collect()),
        crate::registry::Value::Obj(pairs) => {
            let mut m = Map::new();
            for (k, val) in pairs.iter() {
                m.insert(k.to_string(), reg_value(val));
            }
            Value::Object(m)
        }
    }
}

/// `ALIAS_TO_ID[alias] || alias` (registry uiAlias/alias/aliases[]).
fn alias_to_id(alias: &str) -> String {
    for d in crate::registry::all() {
        if d.ui_alias() == Some(alias) || d.alias() == Some(alias) {
            return d.id.to_string();
        }
        if let Some(list) = d.get("aliases").and_then(|v| v.as_arr()) {
            if list.iter().any(|v| v.as_str() == Some(alias)) {
                return d.id.to_string();
            }
        }
    }
    alias.to_string()
}

fn build_info(
    alias: &str,
    provider_id: &str,
    model: &Value,
    kind: &str,
    provider_info: Option<&crate::registry::ProviderDef>,
) -> Value {
    let model_id = model.get("id").and_then(Value::as_str).unwrap_or("");
    let mut out = Map::new();
    out.insert(
        "id".to_string(),
        Value::String(format!("{alias}/{model_id}")),
    );
    out.insert(
        "name".to_string(),
        Value::String(
            model
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(model_id)
                .to_string(),
        ),
    );
    out.insert("kind".to_string(), Value::String(kind.to_string()));
    out.insert("owned_by".to_string(), Value::String(alias.to_string()));
    let endpoint = KIND_ENDPOINT
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, v)| Value::String(v.to_string()))
        .unwrap_or(Value::Null);
    out.insert("endpoint".to_string(), endpoint);
    if let Some(p) = model.get("params").cloned().filter(|v| !v.is_null()) {
        out.insert("params".to_string(), p);
    }
    if let Some(c) = model.get("capabilities").cloned().filter(|v| !v.is_null()) {
        out.insert("capabilities".to_string(), c);
    }
    if let Some(o) = model.get("options").cloned().filter(|v| !v.is_null()) {
        out.insert("options".to_string(), o);
    }
    if let Some(d) = model.get("dimensions").cloned().filter(|v| !v.is_null()) {
        out.insert("dimensions".to_string(), d);
    }
    if let Some(cw) = model.get("contextWindow").cloned().filter(|v| !v.is_null()) {
        out.insert("contextWindow".to_string(), cw);
    }
    if kind == "tts" && TTS_VOICES_API.contains(&provider_id) {
        out.insert(
            "voicesUrl".to_string(),
            Value::String(format!("/v1/audio/voices?provider={provider_id}")),
        );
    }
    if kind == "webSearch" {
        if let Some(def) = provider_info {
            if let Some(cfg) = def.get("searchConfig") {
                let cfg = reg_value(cfg);
                if let Some(v) = cfg.get("searchTypes").cloned() {
                    out.insert("searchTypes".to_string(), v);
                }
                if let Some(v) = cfg.get("maxMaxResults").cloned() {
                    out.insert("maxResults".to_string(), v);
                }
                if let Some(v) = cfg.get("requiredOptions").cloned() {
                    out.insert("required".to_string(), v);
                }
            }
        }
    }
    Value::Object(out)
}

/// `lookup(fullId, requestedKind)`.
fn lookup(full_id: &str, requested_kind: Option<&str>) -> Option<Value> {
    if full_id.is_empty() || !full_id.contains('/') {
        return None;
    }
    let slash = full_id.find('/')?;
    let alias = &full_id[..slash];
    let model_id = &full_id[slash + 1..];
    let provider_id = alias_to_id(alias);
    let provider_info = crate::registry::by_id(&provider_id);

    // PROVIDER_MODELS lookup: coba provider hasil resolve, lalu alias mentah.
    let mut list: Vec<Value> = Vec::new();
    for key in [&provider_id, &alias.to_string()] {
        if let Some(d) = crate::registry::by_id(key) {
            if let Some(models) = d.models() {
                list = models.iter().map(reg_value).collect();
                if !list.is_empty() {
                    break;
                }
            }
        }
    }
    let found = list.iter().find(|x| {
        x.get("id").and_then(Value::as_str) == Some(model_id)
            && requested_kind
                .map(|rk| registry_model_kind(x) == rk)
                .unwrap_or(true)
    });
    if let Some(m) = found {
        let kind = registry_model_kind(m);
        return Some(build_info(alias, &provider_id, m, &kind, provider_info));
    }

    // Web search/fetch — virtual model id "search" / "fetch".
    if model_id == "search" {
        if let Some(def) = provider_info {
            if def.get("searchConfig").is_some() {
                let name = format!("{} Search", def.display_name().unwrap_or(def.id));
                let model = json!({
                    "id": "search",
                    "name": name,
                    "params": ["query", "max_results", "country", "language", "time_range", "domain_filter", "search_type"],
                });
                return Some(build_info(
                    alias,
                    &provider_id,
                    &model,
                    "webSearch",
                    provider_info,
                ));
            }
        }
    }
    if model_id == "fetch" {
        if let Some(def) = provider_info {
            if def.get("fetchConfig").is_some() {
                let name = format!("{} Fetch", def.display_name().unwrap_or(def.id));
                let model = json!({
                    "id": "fetch",
                    "name": name,
                    "params": ["url", "format", "max_characters"],
                });
                return Some(build_info(
                    alias,
                    &provider_id,
                    &model,
                    "webFetch",
                    provider_info,
                ));
            }
        }
    }
    None
}

fn json_resp(data: Value, status: StatusCode) -> Response {
    let mut resp = (status, Json(data)).into_response();
    resp.headers_mut().insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
        axum::http::HeaderValue::from_static("*"),
    );
    resp
}

/// `OPTIONS()`.
pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut().insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
        axum::http::HeaderValue::from_static("*"),
    );
    resp.headers_mut().insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_METHODS,
        axum::http::HeaderValue::from_static("GET, OPTIONS"),
    );
    resp
}

/// `GET(request)` — `?id={alias}/{modelId}[&kind=...]`.
pub async fn get(
    State(_state): State<crate::AppState>,
    Query(params): Query<InfoParams>,
) -> Response {
    let Some(id) = params.id.filter(|s| !s.is_empty()) else {
        return json_resp(
            json!({
                "error": {
                    "message": "Missing required query param: id (e.g. ?id=openai/dall-e-3)",
                    "type": "invalid_request_error",
                }
            }),
            StatusCode::BAD_REQUEST,
        );
    };
    match lookup(&id, params.kind.as_deref()) {
        Some(info) => json_resp(info, StatusCode::OK),
        None => json_resp(
            json!({
                "error": {
                    "message": format!("Model not found: {id}"),
                    "type": "not_found",
                }
            }),
            StatusCode::NOT_FOUND,
        ),
    }
}

pub fn module_name() -> &'static str {
    "src/app/api/v1/models/info/route.js"
}
