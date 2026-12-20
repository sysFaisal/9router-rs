//! Port dari 9router `src/app/api/models/route.js`
//! (`GET/PUT /api/models` — dashboard models, beda dari `/v1/models`).
//!
//! ponytail: `AI_MODELS` asal = flatMap PROVIDER_MODELS; di Rust dibangun
//! dari `crate::registry::all()` (sumber sama). `getProviderAlias`
//! memakai alias/uiAlias registry persis `v1/models/route.rs`.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// `getThinkingLevels` global (`open_sse_providers_thinking_levels`).
fn get_thinking_levels_local(provider: Option<&str>, model: Option<&str>) -> Option<Vec<String>> {
    crate::open_sse_providers_thinking_levels::get_thinking_levels(provider, model)
}

fn get_provider_alias(provider_id: &str) -> String {
    crate::registry::by_id(provider_id)
        .and_then(|d| {
            d.ui_alias()
                .filter(|s| !s.is_empty())
                .or_else(|| d.alias().filter(|s| !s.is_empty()))
        })
        .map(str::to_string)
        .unwrap_or_else(|| provider_id.to_string())
}

fn alias_to_id(alias: &str) -> String {
    for def in crate::registry::all() {
        if let Some(a) = def
            .ui_alias()
            .filter(|s| !s.is_empty())
            .or_else(|| def.alias().filter(|s| !s.is_empty()))
        {
            if a == alias {
                return def.id.to_string();
            }
        }
    }
    alias.to_string()
}

fn caps_value(provider: &str, model: &str, extra: Option<&Value>) -> Value {
    let c = crate::providers_capabilities::get_capabilities_for_model(Some(provider), model);
    let mut caps = json!({
        "vision": c.vision,
        "search": c.search,
        "reasoning": c.reasoning,
        "contextWindow": c.context_window,
        "maxOutput": c.max_output,
    });
    if let Some(extra) = extra.and_then(Value::as_object) {
        if let Some(obj) = caps.as_object_mut() {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    caps
}

fn thinking_field(provider: &str, model: &str) -> Option<Value> {
    let levels = get_thinking_levels_local(Some(provider), Some(model))?;
    if levels.is_empty() {
        return None;
    }
    Some(json!(levels))
}

/// `GET /api/models`
pub async fn get(State(state): State<crate::AppState>, headers: HeaderMap) -> Response {
    let model_aliases = match crate::db::repos::aliasRepo::get_model_aliases(&state.db).await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error fetching models: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch models" })),
            )
                .into_response();
        }
    };
    let disabled = match crate::db::repos::disabledModelsRepo::get_disabled_models(&state.db).await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error fetching models: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch models" })),
            )
                .into_response();
        }
    };

    let alias_for = |full: &str, fallback: &str| -> Value {
        model_aliases
            .get(full)
            .cloned()
            .filter(|v| !v.is_null())
            .unwrap_or_else(|| json!(fallback))
    };

    let mut models: Vec<Value> = Vec::new();

    // AI_MODELS dari registry
    for def in crate::registry::all() {
        let provider = def.id;
        let Some(list) = def.models() else { continue };
        let alias = get_provider_alias(provider);
        let disabled_list: Vec<String> = {
            let by_alias = disabled.get(&alias).and_then(Value::as_array);
            let by_id = disabled.get(provider).and_then(Value::as_array);
            by_alias
                .or(by_id)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        for m in list {
            let Some(model_id) = m.get("id").and_then(crate::registry::Value::as_str) else {
                continue;
            };
            if disabled_list.iter().any(|d| d == model_id) {
                continue;
            }
            let full_model = format!("{provider}/{model_id}");
            let routed_model = format!("{alias}/{model_id}");
            let mut entry = json!({
                "provider": provider,
                "model": model_id,
                "name": m.get("name").and_then(crate::registry::Value::as_str).unwrap_or(model_id),
                "fullModel": full_model,
                "routedModel": routed_model,
                "alias": alias_for(&full_model, model_id),
                "caps": caps_value(provider, model_id, None),
            });
            let obj = entry.as_object_mut().unwrap();
            if let Some(kind) = m.get("kind").and_then(crate::registry::Value::as_str) {
                obj.insert("kind".into(), json!(kind));
            }
            if let Some(kinds) = m.get("kinds").and_then(crate::registry::Value::as_arr) {
                let arr: Vec<&str> = kinds
                    .iter()
                    .filter_map(crate::registry::Value::as_str)
                    .collect();
                if !arr.is_empty() {
                    obj.insert("kinds".into(), json!(arr));
                }
            }
            if let Some(is_free) = m.get("isFree").and_then(crate::registry::Value::as_bool) {
                obj.insert("isFree".into(), json!(is_free));
            }
            if let Some(levels) = thinking_field(provider, model_id) {
                obj.insert("thinking_levels".into(), levels);
            }
            models.push(entry);
        }
    }

    // Custom models: drop shadow persis asal.
    let seen_full: HashSet<String> = models
        .iter()
        .filter_map(|m| {
            m.get("fullModel")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let seen_routed: HashSet<String> = models
        .iter()
        .filter_map(|m| {
            m.get("routedModel")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let custom_models = crate::db::repos::aliasRepo::get_custom_models(&state.db)
        .await
        .unwrap_or_default();
    for m in &custom_models {
        let Some(id) = m
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let kind = m
            .get("kind")
            .or_else(|| m.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("llm");
        if kind != "llm" {
            continue;
        }
        let provider_alias = m.get("providerAlias").and_then(Value::as_str).unwrap_or("");
        let routed_key = format!("{provider_alias}/{id}");
        if seen_routed.contains(&routed_key) || seen_full.contains(&routed_key) {
            continue;
        }
        let provider_id = alias_to_id(provider_alias);
        let full_model = format!("{provider_alias}/{id}");
        let mut entry = json!({
            "provider": provider_alias,
            "model": id,
            "name": m.get("name").and_then(Value::as_str).unwrap_or(id),
            "fullModel": full_model,
            "routedModel": full_model,
            "alias": alias_for(&full_model, id),
            "caps": caps_value(&provider_id, id, m.get("caps")),
        });
        if let Some(levels) = thinking_field(&provider_id, id) {
            entry
                .as_object_mut()
                .unwrap()
                .insert("thinking_levels".into(), levels);
        }
        models.push(entry);
    }

    let bytes = Bytes::from(serde_json::to_vec(&json!({ "models": models })).unwrap_or_default());
    let etag = crate::proxy::compute_weak_etag(&bytes);
    crate::proxy::etag_json_response(&headers, bytes, &etag)
}

/// `PUT /api/models` — set alias. Catatan: asal memanggil
/// `setModelAlias(model, alias)` (model sebagai key) — dipertahankan persis.
pub async fn put(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let model = parsed
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let alias = parsed
        .get("alias")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if model.is_empty() || alias.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Model and alias required" })),
        )
            .into_response();
    }

    let model_aliases = match crate::db::repos::aliasRepo::get_model_aliases(&state.db).await {
        Ok(v) => v,
        Err(_) => json!({}),
    };
    let in_use = model_aliases
        .as_object()
        .map(|obj| {
            obj.iter()
                .any(|(key, val)| val == &json!(alias) && key != &model)
        })
        .unwrap_or(false);
    if in_use {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Alias already in use" })),
        )
            .into_response();
    }

    // set_model_alias(db, alias_key, model_value) — asal: setModelAlias(model, alias)
    if let Err(e) =
        crate::db::repos::aliasRepo::set_model_alias(&state.db, &model, &json!(alias)).await
    {
        tracing::error!("Error updating alias: {e}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Failed to update alias" })),
        )
            .into_response();
    }
    let _ = Map::new();
    Json(json!({ "success": true, "model": model, "alias": alias })).into_response()
}
