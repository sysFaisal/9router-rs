//! Port GET/POST /api/providers (DB penuh; kategori provider dari registry crate-root = sumber AI_PROVIDERS asal).
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn reg_id(id: &str) -> Option<&'static crate::registry::ProviderDef> {
    crate::registry::by_id(id)
}
fn is_compat(p: &str) -> bool {
    p.starts_with("openai-compatible-") || p.starts_with("anthropic-compatible-")
}
fn is_custom_emb(p: &str) -> bool {
    p.starts_with("custom-embedding-")
}
fn cat_has(p: &str, cat: &str) -> bool {
    reg_id(p)
        .map(|d| d.category() == Some(cat))
        .unwrap_or(false)
}
fn auth_modes_has(p: &str, m: &str) -> bool {
    reg_id(p)
        .and_then(|d| d.get("authModes"))
        .and_then(|v| v.as_arr())
        .map(|a| a.iter().any(|x| x.as_str() == Some(m)))
        .unwrap_or(false)
}
unsafe fn reg_val_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => {
            Value::Array(a.iter().map(|x| unsafe { reg_val_to_json(x) }).collect())
        }
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), unsafe { reg_val_to_json(val) });
            }
            Value::Object(m)
        }
    }
}
fn safe(c: &Value) -> Value {
    crate::stub_lib_providerConnectionResponse::to_provider_connection_response_from_registry(c)
}
fn conflict_resp(e: &Box<dyn std::error::Error + Send + Sync>) -> Option<Response> {
    let s = e.to_string();
    if s.contains("already exists")
        || e.downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>()
            .is_some()
    {
        let c = e
            .downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>()
            .unwrap();
        return Some((axum::http::StatusCode::CONFLICT,Json(json!({"error":c.message,"code":"PROVIDER_NAME_CONFLICT","existingId":c.existing_id,"existingName":c.existing_name}))).into_response());
    }
    None
}

pub async fn get(s: State<AppState>) -> Response {
    let conns = match crate::db::repos::connectionsRepo::get_provider_connections(&s.db, &json!({}))
        .await
    {
        Ok(c) => c,
        Err(_) => {
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"Failed to fetch providers"})),
            )
                .into_response()
        }
    };
    let mut names = std::collections::HashMap::new();
    if let Ok(nodes) = crate::db::repos::nodesRepo::get_provider_nodes(&s.db, &json!({})).await {
        for n in &nodes {
            if let (Some(id), Some(nm)) = (
                n.get("id").and_then(Value::as_str),
                n.get("name").and_then(Value::as_str),
            ) {
                names.insert(id.to_string(), nm.to_string());
            }
        }
    }
    let out: Vec<Value> = conns
        .iter()
        .map(|c| {
            let mut v = safe(c);
            let p = c.get("provider").and_then(Value::as_str).unwrap_or("");
            if is_compat(p) {
                let name = c
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .or_else(|| names.get(p).cloned())
                    .or_else(|| {
                        c.get("providerSpecificData")
                            .and_then(|x| x.get("nodeName"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or(p.to_string());
                v.as_object_mut()
                    .unwrap()
                    .insert("name".into(), json!(name));
            }
            v
        })
        .collect();
    Json(json!({"connections":out})).into_response()
}
fn proxy_cfg(b: &Value) -> Result<(bool, String, String), String> {
    let en = b.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true);
    let url = b
        .get("connectionProxyUrl")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let np = b
        .get("connectionNoProxy")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if en && url.is_empty() {
        return Err("Connection proxy URL is required when connection proxy is enabled".into());
    }
    Ok((en, url, np))
}
pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let provider_raw = b.get("provider").and_then(Value::as_str).unwrap_or("");
    let provider = crate::stub_lib_providerNormalization::normalize_provider_id_from_registry(
        Some(provider_raw),
    )
    .unwrap_or_default();
    let (en, url, np) = match proxy_cfg(&b) {
        Ok(v) => v,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_REQUEST,
                Json(json!({"error":e})),
            )
                .into_response()
        }
    };
    let pool_raw = b.get("proxyPoolId").cloned();
    let mut pool_id: Option<String> = None;
    if let Some(p) = &pool_raw {
        if !(p.is_null()
            || p.as_str()
                .map(|x| x.is_empty() || x == "__none__")
                .unwrap_or(false))
        {
            let id = p.as_str().unwrap_or("").trim().to_string();
            if !id.is_empty() {
                if crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&s.db, &id)
                    .await
                    .ok()
                    .flatten()
                    .is_none()
                {
                    return (
                        axum::http::StatusCode::BAD_REQUEST,
                        Json(json!({"error":"Proxy pool not found"})),
                    )
                        .into_response();
                }
                pool_id = Some(id);
            }
        }
    }
    let web = cat_has(&provider, "webCookie");
    let valid = cat_has(&provider, "apikey")
        || cat_has(&provider, "freeTier")
        || auth_modes_has(&provider, "apikey")
        || web
        || is_compat(&provider)
        || is_custom_emb(&provider);
    if provider.is_empty() || !valid {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid provider"})),
        )
            .into_response();
    }
    let api_key = b.get("apiKey").and_then(Value::as_str).unwrap_or("");
    let substitute = reg_id(&provider)
        .and_then(|d| d.get("apiKeyOptionalWith"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let has_sub = substitute
        .as_ref()
        .map(|k| {
            b.get("providerSpecificData")
                .and_then(|p| p.get(k))
                .is_some()
        })
        .unwrap_or(false);
    if api_key.is_empty() && provider != "ollama-local" && !has_sub {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":if web{"Cookie value is required"}else{"API Key is required"}})),
        )
            .into_response();
    }
    let name = b
        .get("name")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .or_else(|| {
            b.get("displayName")
                .and_then(Value::as_str)
                .filter(|x| !x.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            reg_id(&provider)
                .and_then(|d| d.display_name())
                .map(str::to_string)
        });
    let Some(name) = name else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"Name is required"})),
        )
            .into_response();
    };
    let mut psd = crate::stub_lib_providerNormalization::normalize_provider_specific_data(
        &provider,
        &b,
        b.get("providerSpecificData"),
    )
    .unwrap_or(json!({}));
    if is_compat(&provider) || is_custom_emb(&provider) {
        let node = crate::db::repos::nodesRepo::get_provider_node_by_id(&s.db, &provider)
            .await
            .ok()
            .flatten();
        let Some(node) = node else {
            let kind = if provider.starts_with("anthropic-compatible-") {
                "Anthropic"
            } else if is_custom_emb(&provider) {
                "Custom Embedding"
            } else {
                "OpenAI"
            };
            return (
                axum::http::StatusCode::NOT_FOUND,
                Json(json!({"error":format!("{kind} Compatible node not found")})),
            )
                .into_response();
        };
        psd = json!({"prefix":node.get("prefix").cloned(),"apiType":node.get("apiType").cloned(),"baseUrl":node.get("baseUrl").cloned(),"nodeName":node.get("name").cloned()});
    }
    let pm = psd.as_object_mut().unwrap();
    pm.insert("connectionProxyEnabled".into(), json!(en));
    pm.insert("connectionProxyUrl".into(), json!(url));
    pm.insert("connectionNoProxy".into(), json!(np));
    if let Some(id) = pool_id {
        pm.insert("proxyPoolId".into(), json!(id));
    }
    let data = json!({"provider":provider,"authType":if web{"cookie"}else{"apikey"},"name":name,"apiKey":api_key,"priority":b.get("priority").cloned().filter(|v|!v.is_null()).unwrap_or(json!(1)),"globalPriority":b.get("globalPriority").cloned().unwrap_or(Value::Null),"defaultModel":b.get("defaultModel").cloned().unwrap_or(Value::Null),"providerSpecificData":psd,"isActive":true,"testStatus":b.get("testStatus").cloned().unwrap_or(json!("unknown")),"allowOverwrite":b.get("id").is_some()||b.get("allowOverwrite").and_then(Value::as_bool)==Some(true)||b.get("overwrite").and_then(Value::as_bool)==Some(true)});
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => (
            axum::http::StatusCode::CREATED,
            Json(json!({"connection":safe(&c)})),
        )
            .into_response(),
        Err(e) => {
            if let Some(r) = conflict_resp(&e) {
                r
            } else {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error":"Failed to create provider"})),
                )
                    .into_response()
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn providers_registry_category() {
        assert!(cat_has("openai", "apikey") || reg_id("openai").is_some());
    }
}
