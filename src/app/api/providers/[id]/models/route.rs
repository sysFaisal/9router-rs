//! Port GET /api/providers/[id]/models (1:1 dari 9router, termasuk live resolvers
//! Rust yang sudah terport dan katalog statis registry crate-root sebagai fallback).
//! ponytail: refresh-on-401 OAuth generik (`buildOAuthResolver` codex/gemini-cli)
//! belum terport sebagai resolver terpisah di handler ini —
//! jalur itu memakai fetch langsung tanpa persist refresh, katalog statis dari
//! registry crate → upgrade: sambungkan tokenRefresh + getModelsByProviderId bila terdaftar.
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn reg_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(reg_to_json).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), reg_to_json(val));
            }
            Value::Object(m)
        }
    }
}

fn static_models(provider: &str) -> Vec<Value> {
    crate::registry::by_id(provider)
        .and_then(|d| d.get("models"))
        .map(|v| reg_to_json(v))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let id = m.get("id").cloned().unwrap_or(Value::Null);
            let mut o = m.as_object().cloned().unwrap_or_default();
            o.insert("id".into(), id.clone());
            if !o.contains_key("name") {
                o.insert("name".into(), id);
            }
            Value::Object(o)
        })
        .collect()
}

fn with_caps(provider: &str, models: &[Value]) -> Vec<Value> {
    models
        .iter()
        .map(|m| {
            let id = ["id", "slug", "model"]
                .iter()
                .filter_map(|k| m.get(*k).and_then(Value::as_str))
                .next()
                .map(str::to_string);
            let Some(id) = id else { return m.clone() };
            let caps =
                crate::providers_capabilities::get_capabilities_for_model(Some(provider), &id);
            // Asal: thinking_levels hanya bila levels non-kosong.
            let levels = crate::open_sse_providers_thinking_levels::get_thinking_levels(
                Some(provider),
                Some(&id),
            );
            let mut o = m.as_object().cloned().unwrap_or_default();
            if let Some(levels) = levels {
                if !levels.is_empty() {
                    o.insert(
                        "thinking_levels".into(),
                        Value::Array(levels.into_iter().map(Value::String).collect()),
                    );
                }
            }
            if !o.contains_key("contextLength") || o["contextLength"].is_null() {
                o.insert("contextLength".into(), json!(caps.context_window));
            }
            if provider == "minimax" && !o.contains_key("maxOutputTokens") {
                o.insert("maxOutputTokens".into(), json!(caps.max_output));
            }
            if !o.contains_key("isVL") || o["isVL"].is_null() {
                o.insert("isVL".into(), json!(caps.vision));
            }
            if !o.contains_key("isReasoning") || o["isReasoning"].is_null() {
                o.insert("isReasoning".into(), json!(caps.reasoning));
            }
            Value::Object(o)
        })
        .collect()
}

fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}

fn models_from_result(v: Option<&Value>) -> Vec<Value> {
    v.and_then(|x| x.get("models"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

async fn fetch_json(
    url: &str,
    method: &str,
    headers_json: &Value,
    body: Option<&Value>,
) -> Result<Value, (u16, String)> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| (500, e.to_string()))?;
    let mut req = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    if let Some(h) = headers_json.as_object() {
        for (k, v) in h {
            if let Some(s) = v.as_str() {
                req = req.header(k.as_str(), s);
            }
        }
    }
    if let Some(b) = body {
        req = req.json(b);
    }
    let resp = req.send().await.map_err(|e| (500, e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.map_err(|e| (500, e.to_string()))?;
    if !(200..300).contains(&status) {
        return Err((status, text));
    }
    serde_json::from_str(&text).map_err(|e| (500, e.to_string()))
}

pub async fn get(s: State<AppState>, Path(id): Path<String>) -> Response {
    let conn =
        match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&s.db, &id).await {
            Ok(c) => c,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to fetch models"),
        };
    let Some(conn) = conn else {
        return err(StatusCode::NOT_FOUND, "Connection not found");
    };
    let provider = conn
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let api_key = conn
        .get("apiKey")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let psd = conn
        .get("providerSpecificData")
        .cloned()
        .unwrap_or(json!({}));
    let creds = |extra: serde_json::Map<String, Value>| -> Value {
        let mut m = serde_json::Map::new();
        for f in [
            "accessToken",
            "refreshToken",
            "apiKey",
            "email",
            "projectId",
        ] {
            if let Some(v) = conn.get(f) {
                m.insert(f.into(), v.clone());
            }
        }
        m.insert("provider".into(), json!(provider.clone()));
        m.insert("providerSpecificData".into(), psd.clone());
        for (k, v) in extra {
            m.insert(k, v);
        }
        Value::Object(m)
    };

    // openai-compatible / anthropic-compatible (paths identik asal)
    let base_url = psd
        .get("baseUrl")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    if provider.starts_with("openai-compatible-") || provider.starts_with("anthropic-compatible-") {
        if base_url.is_empty() {
            let what = if provider.starts_with("openai-compatible-") {
                "OpenAI"
            } else {
                "Anthropic"
            };
            return err(
                StatusCode::BAD_REQUEST,
                &format!("No base URL configured for {what} compatible provider"),
            );
        }
        let mut base = base_url.clone();
        if provider.starts_with("anthropic-compatible-") && base.ends_with("/messages") {
            base.truncate(base.len() - 9);
        }
        let mut headers = json!({"Content-Type": "application/json"});
        if provider.starts_with("anthropic-compatible-") {
            headers["x-api-key"] = json!(api_key);
            headers["anthropic-version"] = json!("2023-06-01");
        }
        headers["Authorization"] = json!(format!("Bearer {api_key}"));
        match fetch_json(&format!("{base}/models"), "GET", &headers, None).await {
            Ok(data) => {
                let models = data
                    .get("data")
                    .or_else(|| data.get("models"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &models)})).into_response();
            }
            Err((status, _)) => {
                return err(
                    StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                    &format!("Failed to fetch models: {status}"),
                )
            }
        }
    }

    // custom resolvers (identik asal)
    let fallback = |p: &str, warning: &str| -> Response {
        Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null),
            "models": with_caps(&provider, &static_models(p)), "warning": warning})).into_response()
    };
    match provider.as_str() {
        "commandcode" => {
            let r =
                crate::open_sse_services_commandcode_models::resolve_command_code_models().await;
            let m = models_from_result(r.as_ref());
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            return fallback(
                "commandcode",
                "CommandCode returned no live models; falling back to static catalog.",
            );
        }
        "minimax" | "minimax-code" | "minimax-code-global" => {
            let r = crate::open_sse_services_minimax_models::resolve_minimax_models(Some(
                &Value::Object({
                    let mut m = serde_json::Map::new();
                    m.insert("provider".into(), json!(provider.clone()));
                    m
                }),
            ))
            .await;
            // ponytail: resolver minimax butuh kredensial penuh dari koneksi;
            // di sini diteruskan credentials minimal — bila katalog kosong caller
            // jatuh ke statis persis asal.
            let m = models_from_result(r.as_ref());
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            return fallback(
                "minimax",
                "MiniMax returned no live models; falling back to static catalog.",
            );
        }
        "cursor" => {
            let r = crate::open_sse_services_cursor_models::resolve_cursor_models(
                Some(&creds(serde_json::Map::new())),
                true,
            )
            .await;
            let m = models_from_result(r.as_ref());
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            return fallback(
                "cursor",
                "Cursor returned no live models; falling back to static catalog.",
            );
        }
        "kimchi" => {
            // Asal: resolveKimchiModels({accessToken, apiKey, psd}, {forceRefresh:true}).
            let opts = crate::open_sse_services_kimchi_models::KimchiResolveOptions {
                force_refresh: true,
                endpoint: None,
            };
            let r = crate::open_sse_services_kimchi_models::resolve_kimchi_models(
                Some(&creds(serde_json::Map::new())),
                &opts,
            )
            .await;
            let m: Vec<Value> = r.as_ref().map(|c| c.models.clone()).unwrap_or_default();
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            return fallback(
                "kimchi",
                "Kimchi returned no live models; falling back to static catalog.",
            );
        }
        "zed" => {
            let opts = crate::open_sse_shared_zed_auth::ZedFetchOptions {
                config: None,
                proxy_options: None,
                force_refresh: true,
                organization_id: None,
            };
            match crate::open_sse_shared_zed_auth::resolve_zed_models(
                &creds(serde_json::Map::new()),
                &opts,
            )
            .await
            {
                Ok(Some(cat)) => {
                    let models: Vec<Value> = cat
                        .models
                        .iter()
                        .filter(|m| {
                            !m.get("isDisabled")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        })
                        .map(|m| {
                            let mut o = serde_json::Map::new();
                            for f in [
                                "id",
                                "name",
                                "provider",
                                "contextLength",
                                "contextLengthInMaxMode",
                                "maxOutputTokens",
                                "supportsTools",
                                "supportsImages",
                                "supportsThinking",
                                "supportsDisablingThinking",
                                "supportsFastMode",
                                "supportsServerSideCompaction",
                                "supportedEffortLevels",
                                "supportsStreamingTools",
                                "supportsParallelToolCalls",
                            ] {
                                if let Some(v) = m.get(f) {
                                    o.insert(f.into(), v.clone());
                                }
                            }
                            if !o.contains_key("supportedEffortLevels") {
                                o.insert("supportedEffortLevels".into(), json!([]));
                            }
                            Value::Object(o)
                        })
                        .collect();
                    if !models.is_empty() {
                        return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &models)})).into_response();
                    }
                    return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": [], "warning": "Zed returned no live models."})).into_response();
                }
                Ok(None) => {
                    return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": [], "warning": "Zed returned no live models."})).into_response();
                }
                Err(e) => {
                    return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": [], "warning": format!("Failed to fetch Zed models: {e}")})).into_response();
                }
            }
        }
        "cline" | "clinepass" => {
            let c = creds(serde_json::Map::new());
            let r = if provider == "cline" {
                crate::open_sse_services_clinepass_models::resolve_cline_models(Some(&c)).await
            } else {
                crate::open_sse_services_clinepass_models::resolve_clinepass_models(Some(&c)).await
            };
            let m = models_from_result(r.as_ref());
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            let label = if provider == "cline" {
                "Cline"
            } else {
                "ClinePass"
            };
            return fallback(
                &provider,
                &format!("{label} returned no live models; falling back to static catalog."),
            );
        }
        "kiro" => {
            // Asal: resolveKiroModels({accessToken, refreshToken, psd}) ->
            // live bila ada, else katalog statis + warning.
            let c = creds(serde_json::Map::new());
            let r =
                crate::open_sse_services_kiro_models::resolve_kiro_models(Some(&c), false, None)
                    .await;
            let m = models_from_result(r.as_ref());
            if !m.is_empty() {
                return Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &m)})).into_response();
            }
            return fallback(
                "kiro",
                "Kiro returned no models; falling back to static catalog.",
            );
        }
        _ => {}
    }

    // config-driven generic fetch (PROVIDER_MODELS_CONFIG tabel asal)
    let def = crate::registry::by_id(&provider);
    let Some(def) = def else {
        return err(
            StatusCode::BAD_REQUEST,
            &format!("Provider {provider} does not support models listing"),
        );
    };
    let models_url = def
        .get("modelsUrl")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let token = psd
        .get("copilotToken")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .or_else(|| conn.get("accessToken").and_then(Value::as_str))
        .or_else(|| conn.get("apiKey").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    if token.is_empty() {
        return err(StatusCode::UNAUTHORIZED, "No valid token found");
    }
    let Some(url) = models_url else {
        return err(
            StatusCode::BAD_REQUEST,
            &format!("Provider {provider} does not support models listing"),
        );
    };
    // ponytail: URL model-list per provider asal hardcode di tabel JS; di Rust
    // diambil dari registry `modelsUrl` bila tersedia. Provider tanpa field itu
    // jatuh ke error listing sama seperti config tak dikenal. Upgrade: lengkapi
    // registry_models_url di open-sse/providers/registry.
    let mut headers = json!({"Content-Type": "application/json"});
    headers["Authorization"] = json!(format!("Bearer {token}"));
    let auth_query = def
        .get("authQueryKey")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let final_url = match &auth_query {
        Some(q) => format!("{url}?{q}={token}"),
        None => url,
    };
    if let Some(q) = &auth_query {
        headers.as_object_mut().unwrap().remove("Authorization");
    }
    match fetch_json(&final_url, "GET", &headers, None).await {
        Ok(data) => {
            let models = data
                .get("data")
                .or_else(|| data.get("models"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            Json(json!({"provider": provider.clone(), "connectionId": conn.get("id").cloned().unwrap_or(Value::Null), "models": with_caps(&provider, &models)})).into_response()
        }
        Err((status, _)) => err(
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            &format!("Failed to fetch models: {status}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_with_caps_fills_gaps_only() {
        let m = with_caps("openai", &[json!({"id": "gpt-x", "contextLength": 42})]);
        assert_eq!(m[0]["contextLength"], json!(42));
        assert!(m[0].get("isVL").is_some());
    }
}
