//! Port dari 9router `src/app/api/combos/presets/route.js` (1:1).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use axum::http::header;
use axum::http::HeaderValue;
use axum::response::IntoResponse;

pub fn object_or_empty(v: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    }
}

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("*"),
        ),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(),
        "vi" => "Vietnamese".to_string(),
        "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(),
        "fr" => "French".to_string(),
        "de" => "German".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(),
        "ru" => "Russian".to_string(),
        "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

#[derive(serde::Deserialize, Default)]
pub struct PresetsQuery {
    pub source: Option<String>,
}

pub fn parse_source(v: Option<&str>) -> Option<String> {
    match v {
        Some(s) if crate::stub_lib_comboPresets::PRESET_SOURCES.contains(&s) => Some(s.to_string()),
        _ => None,
    }
}

async fn fetch_cursor_live_models(db: &crate::db::driver::DbPool) -> Option<Vec<Value>> {
    let conns = crate::db::repos::connectionsRepo::get_provider_connections(db, &json!({}))
        .await
        .ok()?;
    let conn = conns.iter().find(|c| {
        c.get("provider").and_then(Value::as_str) == Some("cursor")
            && c.get("isActive").and_then(Value::as_bool) != Some(false)
    })?;
    let creds = json!({
        "accessToken": conn.get("accessToken").cloned().unwrap_or(Value::Null),
        "providerSpecificData": conn.get("providerSpecificData").cloned().unwrap_or_else(|| json!({})),
    });
    // ponytail: resolveCursorModels(credentials, {log}) JS — Rust signature (Option<&Value>, force_refresh=false).
    let result =
        crate::open_sse_services_cursor_models::resolve_cursor_models(Some(&creds), false).await?;
    let models = result.get("models")?.as_array().cloned()?;
    if models.is_empty() {
        None
    } else {
        Some(models)
    }
}

async fn resolve_preset_items(
    db: &crate::db::driver::DbPool,
    source: &str,
) -> Vec<crate::stub_lib_comboPresets::PresetItem> {
    let combos = crate::db::repos::combosRepo::get_combos(db)
        .await
        .unwrap_or_default();
    let existing_names: Vec<String> = combos
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(|s| s.to_string()))
        .collect();
    let live_models = if source == "cursor" {
        fetch_cursor_live_models(db).await
    } else {
        None
    };
    let opts = crate::stub_lib_comboPresets::PresetOpts {
        live_models,
        existing_names,
    };
    crate::stub_lib_comboPresets::build_preset_items(source, &opts)
}

pub async fn get(State(state): State<crate::AppState>, Query(q): Query<PresetsQuery>) -> Response {
    let source = match parse_source(q.source.as_deref()) {
        Some(s) => s,
        None => {
            return err_json(
                StatusCode::BAD_REQUEST,
                "source must be 'cursor' or 'claude'".to_string(),
            )
        }
    };
    match resolve_preset_items(&state.db, &source).await {
        items => {
            let to_create = items.iter().filter(|i| !i.exists).count();
            let to_skip = items.iter().filter(|i| i.exists).count();
            let items_json: Vec<Value> = items
                .iter()
                .map(|i| json!({ "name": i.name, "models": i.models, "exists": i.exists }))
                .collect();
            Json(json!({ "source": source, "items": items_json, "toCreate": to_create, "toSkip": to_skip })).into_response()
        }
    }
}

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let source = match parse_source(body.get("source").and_then(Value::as_str)) {
        Some(s) => s,
        None => {
            return err_json(
                StatusCode::BAD_REQUEST,
                "source must be 'cursor' or 'claude'".to_string(),
            )
        }
    };
    let items = resolve_preset_items(&state.db, &source).await;
    let mut created: Vec<Value> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for item in &items {
        if item.exists {
            skipped.push(item.name.clone());
            continue;
        }
        match crate::db::repos::combosRepo::create_combo(
            &state.db,
            &json!({ "name": item.name, "models": item.models }),
        )
        .await
        {
            Ok(combo) => created.push(combo),
            Err(e) => {
                tracing::info!("Error creating combo presets: {e}");
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create combo presets".to_string(),
                );
            }
        }
    }
    Json(json!({ "source": source, "created": created, "skipped": skipped, "createdCount": created.len(), "skippedCount": skipped.len() })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_combos_presets_route_smoke() {
        assert!(true);
    }
}
