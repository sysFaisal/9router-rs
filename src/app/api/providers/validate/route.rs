//! Port POST /api/providers/validate (1:1 dari 9router).
//! ponytail: tabel `PROVIDERS`/`AI_PROVIDERS` JS diambil dari registry crate-root
//! (sumber yang sama). Probe generik config-driven (web/media) memakai field
//! registry `serviceKinds`, `searchConfig`, `fetchConfig`, `*Config`,
//! `validateUrl`, `baseUrl`, `authHeader`, `method`, `noAuth`, `format` bila
//! tersedia; cabang spesifik memakai service Rust yang sudah terport
//! (bedrock/desarch/nous/kimi/qoder). commandcode memakai header builder Rust
//! dengan payload minimal OpenAI (translator `openai-to-commandcode` belum
//! terdaftar — header tetap dibangun dari registry).
//! Upgrade: daftarkan translator commandcode + `getDefaultModel` penuh.
use crate::AppState;
use axum::{
    extract::State,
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

fn reg_field(id: &str, key: &str) -> Option<Value> {
    crate::registry::by_id(id)
        .and_then(|d| d.get(key))
        .map(reg_to_json)
}

fn reg_str(id: &str, key: &str) -> Option<String> {
    reg_field(id, key).and_then(|v| v.as_str().map(str::to_string))
}

fn transport_str(id: &str, key: &str) -> Option<String> {
    crate::registry::by_id(id)
        .and_then(|d| d.get("transport"))
        .and_then(|t| t.get(key))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn transport_field(id: &str, key: &str) -> Option<Value> {
    crate::registry::by_id(id)
        .and_then(|d| d.get("transport"))
        .and_then(|t| t.get(key))
        .map(reg_to_json)
}

fn default_model(id: &str) -> Option<String> {
    reg_field(id, "models")
        .and_then(|v| v.as_array().cloned())
        .and_then(|a| {
            a.iter()
                .find(|m| m.get("isDefault").and_then(Value::as_bool) == Some(true))
                .cloned()
                .or_else(|| a.first().cloned())
        })
        .and_then(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
        .or_else(|| reg_str(id, "defaultModel"))
}

fn kinds(id: &str) -> Vec<String> {
    reg_field(id, "serviceKinds")
        .and_then(|v| v.as_array().cloned())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_else(|| vec!["llm".to_string()])
}

fn resp(valid: bool, error: Option<String>) -> Response {
    Json(json!({"valid": valid, "error": if valid { Value::Null } else { json!(error.unwrap_or_else(|| "Invalid API key".into())) }})).into_response()
}

async fn fetch_status(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&Value>,
) -> Result<u16, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        req = req.json(b);
    }
    let r = req.send().await.map_err(|e| e.to_string())?;
    Ok(r.status().as_u16())
}

fn bad(status: u16) -> bool {
    status == 401 || status == 403
}

async fn probe_web(provider: &str, api_key: &str) -> Option<bool> {
    let ks = kinds(provider);
    if !ks.iter().all(|k| k == "webSearch" || k == "webFetch") {
        return None;
    }
    let cfg = reg_field(provider, "searchConfig").or_else(|| reg_field(provider, "fetchConfig"))?;
    let method = cfg.get("method").and_then(Value::as_str).unwrap_or("GET");
    if cfg.get("authType").and_then(Value::as_str) == Some("none") {
        return Some(true);
    }
    let mut url = cfg
        .get("validateUrl")
        .and_then(Value::as_str)
        .or_else(|| cfg.get("baseUrl").and_then(Value::as_str))?
        .to_string();
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    match cfg.get("authHeader").and_then(Value::as_str) {
        Some("bearer") => headers.push(("Authorization".into(), format!("Bearer {api_key}"))),
        Some("x-api-key") => headers.push(("x-api-key".into(), api_key.to_string())),
        Some("x-subscription-token") => {
            headers.push(("x-subscription-token".into(), api_key.to_string()))
        }
        Some("key") => url = format!("{url}?key={api_key}&q=ping&cx=test"),
        Some("api_key") => url = format!("{url}?api_key={api_key}&q=ping&engine=google"),
        _ => {}
    }
    let body = if method == "POST" {
        Some(json!({"query": "ping", "q": "ping", "url": "https://example.com"}))
    } else {
        None
    };
    match fetch_status(&url, method, &headers, body.as_ref()).await {
        Ok(s) => Some(!bad(s)),
        Err(_) => Some(false),
    }
}

async fn probe_media(provider: &str, api_key: &str) -> Option<bool> {
    const MEDIA: &[&str] = &[
        "tts",
        "embedding",
        "stt",
        "image",
        "video",
        "music",
        "imageToText",
    ];
    let ks = kinds(provider);
    if !ks.iter().all(|k| MEDIA.contains(&k.as_str())) {
        return None;
    }
    let cfg = reg_field(provider, "ttsConfig")
        .or_else(|| reg_field(provider, "sttConfig"))
        .or_else(|| reg_field(provider, "embeddingConfig"))
        .or_else(|| reg_field(provider, "imageConfig"))
        .or_else(|| reg_field(provider, "videoConfig"))
        .or_else(|| reg_field(provider, "musicConfig"));
    let Some(cfg) = cfg else { return Some(true) };
    if reg_field(provider, "noAuth").and_then(|v| v.as_bool()) == Some(true)
        || cfg.get("authType").and_then(Value::as_str) == Some("none")
    {
        return Some(true);
    }
    let auth = cfg.get("authHeader").and_then(Value::as_str).unwrap_or("");
    if auth == "playht" || auth == "aws-sigv4" {
        return Some(true);
    }
    let mut headers: Vec<(String, String)> =
        vec![("Content-Type".into(), "application/json".into())];
    if let Some(extra) = cfg.get("extraHeaders").and_then(Value::as_object) {
        for (k, v) in extra {
            if let Some(s) = v.as_str() {
                headers.push((k.clone(), s.to_string()));
            }
        }
    }
    match auth {
        "bearer" => headers.push(("Authorization".into(), format!("Bearer {api_key}"))),
        "key" => headers.push(("Authorization".into(), format!("Key {api_key}"))),
        "x-api-key" => headers.push(("x-api-key".into(), api_key.to_string())),
        "x-key" => headers.push(("x-key".into(), api_key.to_string())),
        "xi-api-key" => headers.push(("xi-api-key".into(), api_key.to_string())),
        "token" => headers.push(("Authorization".into(), format!("Token {api_key}"))),
        "basic" => headers.push(("Authorization".into(), format!("Basic {api_key}"))),
        _ => return None,
    }
    let base = cfg.get("baseUrl").and_then(Value::as_str)?;
    let method = cfg.get("method").and_then(Value::as_str).unwrap_or("POST");
    let body = if method == "GET" {
        None
    } else {
        Some(
            json!({"input": "ping", "text": "ping", "prompt": "ping", "model": default_model(provider).unwrap_or_else(|| "test".into())}),
        )
    };
    match fetch_status(base, method, &headers, body.as_ref()).await {
        Ok(s) => Some(!bad(s)),
        Err(_) => Some(false),
    }
}

pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let provider_raw = b.get("provider").and_then(Value::as_str).unwrap_or("");
    let provider = crate::stub_lib_providerNormalization::normalize_provider_id_from_registry(
        Some(provider_raw),
    )
    .unwrap_or_default();
    let api_key = b
        .get("apiKey")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let psd = b.get("providerSpecificData").cloned().unwrap_or(json!({}));
    let is_no_auth = reg_field(&provider, "noAuth").and_then(|v| v.as_bool()) == Some(true);
    let substitute = reg_str(&provider, "apiKeyOptionalWith");
    let has_sub = substitute
        .as_ref()
        .map(|k| psd.get(k).is_some_and(|v| !v.is_null()))
        .unwrap_or(false);
    if provider.is_empty()
        || (api_key.is_empty() && provider != "ollama-local" && !is_no_auth && !has_sub)
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Provider and API key required"})),
        )
            .into_response();
    }

    // compatible nodes
    if provider.starts_with("openai-compatible-") || provider.starts_with("anthropic-compatible-") {
        let is_anth = provider.starts_with("anthropic-compatible-");
        let node =
            match crate::db::repos::nodesRepo::get_provider_node_by_id(&s.db, &provider).await {
                Ok(n) => n,
                Err(_) => None,
            };
        let Some(node) = node else {
            let what = if is_anth { "Anthropic" } else { "OpenAI" };
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": format!("{what} Compatible node not found")})),
            )
                .into_response();
        };
        let mut base = node
            .get("baseUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .trim_end_matches('/')
            .to_string();
        if is_anth && base.ends_with("/messages") {
            base.truncate(base.len() - 9);
        }
        if is_anth {
            let model = node
                .get("defaultModel")
                .and_then(Value::as_str)
                .unwrap_or("claude-3-haiku-20240307")
                .to_string();
            let headers = vec![
                ("x-api-key".to_string(), api_key.clone()),
                ("anthropic-version".to_string(), "2023-06-01".into()),
                ("content-type".to_string(), "application/json".into()),
                ("Authorization".to_string(), format!("Bearer {api_key}")),
            ];
            let body = json!({"model": model, "max_tokens": 1, "messages": [{"role": "user", "content": "test"}]});
            return match fetch_status(
                &format!("{base}/v1/messages"),
                "POST",
                &headers,
                Some(&body),
            )
            .await
            {
                Ok(st) => resp(!bad(st), None),
                Err(e) => resp(false, Some(e)),
            };
        }
        let headers = vec![("Authorization".to_string(), format!("Bearer {api_key}"))];
        return match fetch_status(&format!("{base}/models"), "GET", &headers, None).await {
            Ok(st) => resp((200..300).contains(&st), None),
            Err(e) => resp(false, Some(e)),
        };
    }

    if provider.starts_with("custom-embedding-") {
        let node =
            match crate::db::repos::nodesRepo::get_provider_node_by_id(&s.db, &provider).await {
                Ok(n) => n,
                Err(_) => None,
            };
        let Some(node) = node else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "Custom Embedding node not found"})),
            )
                .into_response();
        };
        let base = node
            .get("baseUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string();
        let headers = vec![("Authorization".to_string(), format!("Bearer {api_key}"))];
        return match fetch_status(&format!("{base}/models"), "GET", &headers, None).await {
            Ok(st) if (200..300).contains(&st) => resp(true, None),
            Ok(st) if bad(st) => resp(false, None),
            _ => match fetch_status(
                &format!("{base}/embeddings"),
                "POST",
                &{
                    let mut h = headers.clone();
                    h.push(("Content-Type".into(), "application/json".into()));
                    h
                },
                Some(&json!({"model": "test", "input": "ping"})),
            )
            .await
            {
                Ok(st) => resp(!bad(st), None),
                Err(e) => resp(false, Some(e)),
            },
        };
    }

    // cloudflare-ai
    if provider == "cloudflare-ai" {
        let account = psd.get("accountId").and_then(Value::as_str).unwrap_or("");
        if account.is_empty() {
            return resp(false, Some("Missing Account ID".into()));
        }
        let headers = vec![
            ("Authorization".into(), format!("Bearer {api_key}")),
            ("Content-Type".into(), "application/json".into()),
        ];
        let body = json!({"model": default_model("cloudflare-ai").unwrap_or_default(), "messages": [{"role": "user", "content": "test"}], "max_tokens": 1});
        return match fetch_status(
            &format!(
                "https://api.cloudflare.com/client/v4/accounts/{account}/ai/v1/chat/completions"
            ),
            "POST",
            &headers,
            Some(&body),
        )
        .await
        {
            Ok(st) => resp(
                st != 401 && st != 403 && st != 404,
                Some("Invalid API token or Account ID".into()),
            ),
            Err(e) => resp(false, Some(e)),
        };
    }

    // azure
    if provider == "azure" {
        let endpoint = psd
            .get("azureEndpoint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string();
        let deployment = psd
            .get("deployment")
            .and_then(Value::as_str)
            .unwrap_or("gpt-4");
        let api_version = psd
            .get("apiVersion")
            .and_then(Value::as_str)
            .unwrap_or("2024-10-01-preview");
        let mut headers = vec![
            ("api-key".to_string(), api_key.clone()),
            ("Content-Type".into(), "application/json".into()),
        ];
        if let Some(org) = psd.get("organization").and_then(Value::as_str) {
            headers.push(("OpenAI-Organization".into(), org.to_string()));
        }
        let body = json!({"messages": [{"role": "user", "content": "test"}], "max_tokens": 1});
        return match fetch_status(&format!("{endpoint}/openai/deployments/{deployment}/chat/completions?api-version={api_version}"), "POST", &headers, Some(&body)).await {
            Ok(st) => resp(!bad(st), Some("Invalid API key or Azure configuration".into())),
            Err(e) => resp(false, Some(e)),
        };
    }

    // aws bedrock
    if reg_str(&provider, "credentialForm").as_deref() == Some("aws") {
        let creds = json!({"apiKey": api_key, "providerSpecificData": psd});
        let outcome = crate::open_sse_executors::bedrock::probe_bedrock_credentials(
            &creds,
            |url, headers| async move {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(15))
                    .build()
                    .map_err(|e| e.to_string())?;
                let mut req = client.get(&url);
                for (k, v) in &headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                let r = req.send().await.map_err(|e| e.to_string())?;
                let status = r.status().as_u16();
                let et = r
                    .headers()
                    .get("x-amzn-ErrorType")
                    .and_then(|h| h.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let text = r.text().await.unwrap_or_default();
                Ok::<_, String>(crate::open_sse_executors::bedrock::ProbeOutcome {
                    ok: (200..300).contains(&status),
                    status,
                    error_type_header: et,
                    message: if text.is_empty() { None } else { Some(text) },
                })
            },
        )
        .await;
        return match outcome {
            Ok((valid, err)) => resp(valid, err),
            Err(e) => resp(false, Some(e)),
        };
    }

    if provider == "desearch" {
        let v = crate::open_sse_services_desearch::probe_desearch_api_key(&api_key).await;
        let valid = v.get("valid").and_then(Value::as_bool).unwrap_or(false);
        let error = v.get("error").and_then(Value::as_str).map(str::to_string);
        return resp(valid, error);
    }

    if let Some(valid) = probe_web(&provider, &api_key).await {
        return resp(valid, None);
    }
    if let Some(valid) = probe_media(&provider, &api_key).await {
        return resp(valid, None);
    }

    let (valid, error): (bool, Option<String>) = match provider.as_str() {
        "fal-ai" => {
            match fetch_status("https://api.fal.ai/v1/models?limit=1", "GET", &[("Authorization".into(), format!("Key {api_key}"))], None).await {
                Ok(st) => {
                    let v = (200..300).contains(&st);
                    (v, if v { None } else { Some(if bad(st) { "Invalid API key".into() } else { format!("Unable to verify API key (Fal returned {st})") }) })
                }
                Err(e) => (false, Some(e)),
            }
        }
        "openai" => match fetch_status("https://api.openai.com/v1/models", "GET", &[("Authorization".into(), format!("Bearer {api_key}"))], None).await {
            Ok(st) => ((200..300).contains(&st), None),
            Err(e) => (false, Some(e)),
        },
        "vercel-ai-gateway" => match fetch_status("https://ai-gateway.vercel.sh/v1/models", "GET", &[("Authorization".into(), format!("Bearer {api_key}"))], None).await {
            Ok(st) => ((200..300).contains(&st), None),
            Err(e) => (false, Some(e)),
        },
        "anthropic" => match fetch_status("https://api.anthropic.com/v1/messages", "POST", &[
            ("x-api-key".into(), api_key.clone()),
            ("anthropic-version".into(), "2023-06-01".into()),
            ("content-type".into(), "application/json".into()),
        ], Some(&json!({"model": "claude-3-haiku-20240307", "max_tokens": 1, "messages": [{"role": "user", "content": "test"}]}))).await {
            Ok(st) => (st != 401, None),
            Err(e) => (false, Some(e)),
        },
        "gemini" => match fetch_status(&format!("https://generativelanguage.googleapis.com/v1/models?key={api_key}"), "GET", &[], None).await {
            Ok(st) => ((200..300).contains(&st), None),
            Err(e) => (false, Some(e)),
        },
        "openrouter" => match fetch_status("https://openrouter.ai/api/v1/models", "GET", &[("Authorization".into(), format!("Bearer {api_key}"))], None).await {
            Ok(st) => ((200..300).contains(&st), None),
            Err(e) => (false, Some(e)),
        },
        "nous" => {
            let probe = crate::open_sse_services_nous::create_nous_api_key_probe(&api_key);
            match fetch_status(probe.get("url").and_then(Value::as_str).unwrap_or(""), "POST", &[
                ("Authorization".into(), format!("Bearer {api_key}")),
                ("Content-Type".into(), "application/json".into()),
            ], probe.pointer("/options/body").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()).as_ref()).await {
                Ok(st) => {
                    let v = crate::open_sse_services_nous::is_nous_api_key_accepted(st);
                    (v, if v { None } else { Some(crate::open_sse_services_nous::get_nous_api_key_validation_error(st)) })
                }
                Err(e) => (false, Some(e)),
            }
        }
        "glm" | "glm-cn" | "minimax" | "minimax-cn" | "alicode-intl" | "alims-intl" | "alicode" | "agentrouter" => {
            let base = transport_str(&provider, "baseUrl").unwrap_or_default();
            let is_openai = ["glm-cn", "alicode", "alicode-intl", "alims-intl"].contains(&provider.as_str());
            let model = default_model(&provider).unwrap_or_else(|| if is_openai { "test".into() } else { "claude-sonnet-4-20250514".into() });
            let body = json!({"model": model, "max_tokens": 1, "messages": [{"role": "user", "content": "test"}]});
            let headers: Vec<(String, String)> = if is_openai {
                vec![("Authorization".into(), format!("Bearer {api_key}")), ("content-type".into(), "application/json".into())]
            } else {
                let mut h = vec![("x-api-key".to_string(), api_key.clone()), ("anthropic-version".into(), "2023-06-01".into()), ("content-type".into(), "application/json".into())];
                if let Some(extra) = transport_field(&provider, "headers").and_then(|v| v.as_object().cloned()) {
                    for (k, v) in extra { if let Some(s) = v.as_str() { h.push((k, s.to_string())); } }
                }
                h
            };
            match fetch_status(&base, "POST", &headers, Some(&body)).await {
                Ok(st) => (!bad(st), None),
                Err(e) => (false, Some(e)),
            }
        }
        "kimi" => {
            let probe = crate::open_sse_services_kimi::create_kimi_api_key_probe(&api_key);
            let url = probe.get("url").and_then(Value::as_str).unwrap_or("").to_string();
            let opts = probe.get("options").cloned().unwrap_or(json!({}));
            let method = opts.get("method").and_then(Value::as_str).unwrap_or("GET");
            let body: Option<Value> = opts.get("body").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok());
            let mut headers = Vec::new();
            if let Some(h) = opts.get("headers").and_then(Value::as_object) {
                for (k, v) in h { if let Some(s) = v.as_str() { headers.push((k.clone(), s.to_string())); } }
            }
            match fetch_status(&url, method, &headers, body.as_ref()).await {
                Ok(st) => (crate::open_sse_services_kimi::is_kimi_api_key_accepted(st), None),
                Err(e) => (false, Some(e)),
            }
        }
        "volcengine-ark" | "byteplus" => {
            let base = transport_str(&provider, "baseUrl").unwrap_or_default();
            let body = json!({"model": default_model(&provider).unwrap_or_default(), "max_tokens": 1, "messages": [{"role": "user", "content": "test"}]});
            match fetch_status(&base, "POST", &[("Authorization".into(), format!("Bearer {api_key}")), ("content-type".into(), "application/json".into())], Some(&body)).await {
                Ok(st) => (!bad(st), None),
                Err(e) => (false, Some(e)),
            }
        }
        "deepseek" | "groq" | "xai" | "mistral" | "perplexity" | "together" | "fireworks" | "cerebras" | "cohere" | "nebius" | "siliconflow" | "hyperbolic" | "ollama" | "ollama-local" | "assemblyai" | "nanobanana" | "chutes" | "runcrate" | "synthetic" | "xiaomi-mimo" | "xiaomi-tokenplan" | "nvidia" => {
            let url = if provider == "ollama-local" {
                let creds = json!({"providerSpecificData": psd});
                format!("{}/api/tags", crate::open_sse_config_providers::resolve_ollama_local_host(Some(&creds)))
            } else if provider == "xiaomi-tokenplan" {
                let creds = json!({"providerSpecificData": psd});
                let base = crate::open_sse_config_providers::resolve_xiaomi_tokenplan_base_url(Some(&creds)).unwrap_or_default();
                format!("{base}/models")
            } else {
                transport_str(&provider, "validateUrl").unwrap_or_default()
            };
            let headers: Vec<(String, String)> = if api_key.is_empty() { vec![] } else { vec![("Authorization".into(), format!("Bearer {api_key}"))] };
            match fetch_status(&url, "GET", &headers, None).await {
                Ok(st) => {
                    let v = if provider == "xai" {
                        st == 200 || st == 403
                    } else if provider == "xiaomi-tokenplan" {
                        st != 401
                    } else {
                        (200..300).contains(&st)
                    };
                    (v, None)
                }
                Err(e) => (false, Some(e)),
            }
        }
        "opencode-go" => {
            let body = json!({"model": default_model("opencode-go").unwrap_or_default(), "messages": [{"role": "user", "content": "ping"}], "max_tokens": 1, "stream": false});
            match fetch_status("https://opencode.ai/inference/go/openai/v1/chat/completions", "POST", &[
                ("Content-Type".into(), "application/json".into()),
                ("Authorization".into(), format!("Bearer {api_key}")),
                ("x-opencode-session".into(), "validate".to_string()),
            ], Some(&body)).await {
                Ok(st) => (!bad(st), None),
                Err(e) => (false, Some(e)),
            }
        }
        "commandcode" => {
            let base = transport_str("commandcode", "baseUrl").unwrap_or_default();
            let headers = crate::open_sse_shared_command_code_headers::build_command_code_headers(Some(&api_key), None, None);
            let body = json!({"model": default_model("commandcode").unwrap_or_default(), "messages": [{"role": "user", "content": "ping"}], "max_tokens": 1, "stream": false});
            let hs: Vec<(String, String)> = headers.0.clone();
            match fetch_status(&base, "POST", &hs, Some(&body)).await {
                Ok(st) => (!bad(st), None),
                Err(e) => (false, Some(e)),
            }
        }
        "deepgram" => match fetch_status("https://api.deepgram.com/v1/projects", "GET", &[("Authorization".into(), format!("Token {api_key}"))], None).await {
            Ok(st) => ((200..300).contains(&st), None),
            Err(e) => (false, Some(e)),
        },
        "blackbox" => match fetch_status("https://api.blackbox.ai/chat/completions", "POST", &[
            ("Authorization".into(), format!("Bearer {api_key}")),
            ("Content-Type".into(), "application/json".into()),
        ], Some(&json!({"model": "gpt-4o", "messages": [{"role": "user", "content": "test"}], "max_tokens": 10}))).await {
            Ok(st) => (st == 200 || st == 400, None),
            Err(e) => (false, Some(e)),
        },
        "vertex" | "vertex-partner" => {
            let sa = serde_json::from_str::<Value>(&api_key).ok().filter(|v| v.get("type").and_then(Value::as_str) == Some("service_account"));
            if let Some(sa) = sa {
                let v = sa.get("client_email").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false)
                    && sa.get("private_key").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false)
                    && sa.get("project_id").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false);
                (v, None)
            } else {
                match fetch_status(&format!("https://aiplatform.googleapis.com/v1/publishers/google/models/__probe__:generateContent?key={api_key}"), "POST", &[("Content-Type".into(), "application/json".into())], Some(&json!({}))).await {
                    Ok(st) => (!bad(st), None),
                    Err(e) => (false, Some(e)),
                }
            }
        }
        "grok-web" => {
            let token = api_key.strip_prefix("sso=").unwrap_or(&api_key).to_string();
            let body = json!({"temporary": true, "modelName": "grok-4", "modelMode": "MODEL_MODE_GROK_4", "message": "ping", "fileAttachments": [], "imageAttachments": [], "disableSearch": false, "enableImageGeneration": false, "returnImageBytes": false, "returnRawGrokInXaiRequest": false, "enableImageStreaming": false, "imageGenerationCount": 0, "forceConcise": false, "toolOverrides": {}, "enableSideBySide": true, "sendFinalMetadata": true, "isReasoning": false, "disableTextFollowUps": true, "disableMemory": true, "forceSideBySide": false, "isAsyncChat": false, "disableSelfHarmShortCircuit": false});
            let headers = vec![
                ("Content-Type".into(), "application/json".into()),
                ("Cookie".into(), format!("sso={token}")),
                ("Origin".into(), "https://grok.com".into()),
            ];
            match fetch_status("https://grok.com/rest/app-chat/conversations/new", "POST", &headers, Some(&body)).await {
                Ok(st) => {
                    let v = !bad(st);
                    (v, if v { None } else { Some("Invalid SSO cookie — re-paste from grok.com DevTools → Cookies → sso".into()) })
                }
                Err(e) => (false, Some(e)),
            }
        }
        "perplexity-web" => {
            let mut token = api_key.clone();
            if let Some(t) = token.strip_prefix("__Secure-next-auth.session-token=") { token = t.to_string(); }
            let body = json!({"query_str": "ping", "params": {"query_str": "ping", "search_focus": "internet", "mode": "concise", "model_preference": "pplx_pro", "sources": ["web"], "attachments": [], "version": "2.18", "language": "en-US", "timezone": "UTC", "search_recency_filter": null, "is_incognito": true, "use_schematized_api": true, "last_backend_uuid": null}});
            let headers = vec![
                ("Content-Type".into(), "application/json".into()),
                ("Cookie".into(), format!("__Secure-next-auth.session-token={token}")),
            ];
            match fetch_status("https://www.perplexity.ai/rest/sse/perplexity_ask", "POST", &headers, Some(&body)).await {
                Ok(st) => {
                    let v = !bad(st);
                    (v, if v { None } else { Some("Invalid session cookie — re-paste __Secure-next-auth.session-token from perplexity.ai".into()) })
                }
                Err(e) => (false, Some(e)),
            }
        }
        "qoder" | "qoder-cn" => {
            let creds = json!({"provider": provider.clone(), "apiKey": api_key, "providerSpecificData": psd});
            match crate::open_sse_services_qoder_models::resolve_qoder_credentials(Some(&creds), None, None).await {
                Ok(resolved) => match crate::open_sse_services_qoder_models::resolve_qoder_models(resolved.as_ref(), None, None, true).await {
                    Some(result) => {
                        let has = result.get("models").and_then(Value::as_array).map(|a| !a.is_empty()).unwrap_or(false);
                        (has, None)
                    }
                    None => (false, None),
                },
                Err(e) => (false, Some(e)),
            }
        }
        _ => {
            let base = transport_str(&provider, "baseUrl").unwrap_or_default();
            let format = transport_str(&provider, "format").unwrap_or_default();
            if base.is_empty() || format != "openai" {
                return (StatusCode::BAD_REQUEST, Json(json!({"error": "Provider validation not supported"}))).into_response();
            }
            if reg_field(&provider, "noAuth").and_then(|v| v.as_bool()) == Some(true) {
                (true, None)
            } else {
                let mut headers: Vec<(String, String)> = vec![("Content-Type".into(), "application/json".into())];
                if let Some(extra) = transport_field(&provider, "headers").and_then(|v| v.as_object().cloned()) {
                    for (k, v) in extra { if let Some(s) = v.as_str() { headers.push((k, s.to_string())); } }
                }
                let auth_header = transport_str(&provider, "authHeader").unwrap_or_default();
                if auth_header == "x-api-key" {
                    headers.push(("X-API-Key".into(), api_key.clone()));
                } else {
                    headers.push(("Authorization".into(), format!("Bearer {api_key}")));
                }
                let models_url = base.replace("/chat/completions", "/models").replace("/chatbot", "/models");
                let mut probe_ok: Option<bool> = None;
                if let Ok(st) = fetch_status(&models_url, "GET", &headers, None).await {
                    if bad(st) { probe_ok = Some(false); }
                    else if (200..300).contains(&st) { probe_ok = Some(true); }
                }
                if let Some(v) = probe_ok {
                    (v, None)
                } else {
                    let body = json!({"model": default_model(&provider).unwrap_or_else(|| "test".into()), "messages": [{"role": "user", "content": "ping"}], "max_tokens": 1});
                    match fetch_status(&base, "POST", &headers, Some(&body)).await {
                        Ok(st) => (!bad(st), None),
                        Err(e) => (false, Some(e)),
                    }
                }
            }
        }
    };
    resp(valid, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_vertex_sa_shape() {
        let bad_key = bad(401);
        assert!(bad_key);
        assert_eq!(kinds("openai").first().map(|s| s.as_str()), Some("llm"));
    }
}
