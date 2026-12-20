//! Port dari 9router `src/app/api/cli-tools/antigravity-mitm/alias/route.js` (1:1).
//! PUT digate DNS per-tool (`getMitmStatus` nyata), mappings difilter
//! (model non-kosong, di-trim), ditulis ke DB + cache JSON `mitm/aliases.json`
//! lewat `writeAliasForTool` persis asal.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

use crate::AppState;

/// `filtered` asal: entri dengan `model.trim()` non-kosong, nilai di-trim.
fn filter_mappings(mappings: &Value) -> Value {
    let mut filtered = Map::new();
    let entries: Vec<(String, &Value)> = match mappings {
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(arr) => arr
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => Vec::new(),
    };
    for (alias, model) in entries {
        if let Some(s) = model.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                filtered.insert(alias, Value::String(trimmed.to_string()));
            }
        }
    }
    Value::Object(filtered)
}

pub async fn get(s: State<AppState>, Query(q): Query<HashMap<String, String>>) -> Response {
    let tool = q.get("tool").map(|x| x.as_str());
    match crate::db::repos::aliasRepo::get_mitm_alias(&s.db, tool).await {
        Ok(a) => Json(json!({ "aliases": a })).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Failed to fetch aliases" })),
        )
            .into_response(),
    }
}

pub async fn put(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let tool = b.get("tool").and_then(Value::as_str).unwrap_or("");
    let mappings = b.get("mappings");
    let valid_mappings = matches!(mappings, Some(Value::Object(_)) | Some(Value::Array(_)));
    if tool.is_empty() || !valid_mappings {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "tool and mappings required" })),
        )
            .into_response();
    }
    let mappings = mappings.unwrap();

    // DNS gate per-tool persis asal.
    let status = crate::stub_mitm_manager::get_mitm_status().await;
    if !status.dns_status.get(tool).copied().unwrap_or(false) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": format!("DNS must be enabled for {tool} before editing model mappings")
            })),
        )
            .into_response();
    }

    let filtered = filter_mappings(mappings);
    if crate::db::repos::aliasRepo::set_mitm_alias_all(&s.db, tool, &filtered)
        .await
        .is_err()
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Failed to save aliases" })),
        )
            .into_response();
    }
    crate::stub_lib_mitmAliasCache::write_alias_for_tool(tool, &filtered);
    Json(json!({ "success": true, "aliases": filtered })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_keeps_trimmed_nonempty_only() {
        let input = json!({ "a": "  model/x  ", "b": "", "c": "   ", "d": 3 });
        assert_eq!(filter_mappings(&input), json!({ "a": "model/x" }));
    }
}
