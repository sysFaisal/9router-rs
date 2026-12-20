//! Port GET/POST /api/oauth/[provider]/[action] (dinamis, 1:1 dari 9router).
//! ponytail: `chatgpt` start-proxy memakai getter session Rust
//! (`get_chat_gpt_session_status`) — payload `serverSide` dihitung dari
//! registrasi yang sama seperti asal. `xiaomi-mimo` authorize memakai
//! `generate_key_pair` Rust yang saat ini Err eksplisit (kripto X25519 belum
//! terport) — kegagalan diteruskan apa adanya, tidak dibuat URL palsu.
//! Lease (`minimaxCodeLease`) memakai transport default Rust yang terdaftar.
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

type Params = (String, String);

fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}

fn iso_plus(expires_in: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    format!("{}", now + expires_in * 1000)
}

async fn save_oauth_connection(
    db: &crate::db::driver::DbPool,
    provider: &str,
    data: &Value,
    reconnect_id: Option<&str>,
) -> Result<Value, String> {
    let Some(rid) = reconnect_id else {
        return crate::db::repos::connectionsRepo::create_provider_connection(db, data)
            .await
            .map_err(|e| e.to_string());
    };
    let existing = crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, rid)
        .await
        .map_err(|e| e.to_string())?;
    let Some(existing) = existing else {
        return Err(
            "RECONNECT_NOT_FOUND:Connection to reconnect not found for this provider".into(),
        );
    };
    if existing.get("provider").and_then(Value::as_str) != Some(provider) {
        return Err(
            "RECONNECT_NOT_FOUND:Connection to reconnect not found for this provider".into(),
        );
    }
    let mut fresh = serde_json::Map::new();
    if let Some(obj) = data.as_object() {
        for (k, v) in obj {
            if [
                "name",
                "priority",
                "isActive",
                "providerSpecificData",
                "expiresAt",
            ]
            .contains(&k.as_str())
            {
                continue;
            }
            if !v.is_null() {
                fresh.insert(k.clone(), v.clone());
            }
        }
    }
    fresh.insert(
        "expiresAt".into(),
        data.get("expiresAt").cloned().unwrap_or(Value::Null),
    );
    if let Some(psd) = data.get("providerSpecificData") {
        if !psd.is_null() {
            let mut merged = existing
                .get("providerSpecificData")
                .cloned()
                .unwrap_or(json!({}));
            if let (Some(m), Some(p)) = (merged.as_object_mut(), psd.as_object()) {
                for (k, v) in p {
                    m.insert(k.clone(), v.clone());
                }
            }
            fresh.insert("providerSpecificData".into(), merged);
        }
    }
    let eid = existing
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    crate::db::repos::connectionsRepo::update_provider_connection(db, &eid, &Value::Object(fresh))
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Connection to reconnect not found for this provider".to_string())
}

fn conn_summary(c: &Value) -> Value {
    json!({
        "id": c.get("id").cloned().unwrap_or(Value::Null),
        "provider": c.get("provider").cloned().unwrap_or(Value::Null),
        "email": c.get("email").cloned().unwrap_or(Value::Null),
        "displayName": c.get("displayName").cloned().unwrap_or(Value::Null),
    })
}

fn auth_data_json(ad: &crate::oauth::providers::index::AuthData) -> Value {
    let mut o = json!({
        "authUrl": ad.auth_url,
        "state": ad.state,
        "codeVerifier": ad.code_verifier,
        "codeChallenge": ad.code_challenge,
        "redirectUri": ad.redirect_uri,
        "flowType": ad.flow_type,
        "fixedPort": ad.fixed_port,
        "callbackPath": ad.callback_path,
    });
    if let Some(s) = &ad.system_id {
        o["systemId"] = json!(s);
    }
    if let Some(n) = &ad.nonce {
        o["nonce"] = json!(n);
    }
    o
}

fn proxy_json(r: &crate::oauth::utils::server::ProxyStartResult) -> Value {
    let mut o = json!({"success": r.success});
    if let Some(p) = r.port {
        o["port"] = json!(p);
    }
    if let Some(u) = &r.callback_url {
        o["callbackUrl"] = json!(u);
    }
    if let Some(reason) = &r.reason {
        o["reason"] = json!(reason);
    }
    o
}

const NO_PKCE_DEVICE: &[&str] = &[
    "github",
    "kiro",
    "kimi",
    "kimi-coding",
    "kilocode",
    "codebuddy-cn",
    "codebuddy-intl",
    "qoder",
    "qoder-cn",
    "grok-cli",
    "muse",
    "glm",
    "nous",
    "opencode-go",
    "opencode-zen",
    "opendesign-go",
];
const NO_PKCE_POLL: &[&str] = &[
    "github",
    "kimi",
    "kimi-coding",
    "kilocode",
    "codebuddy-cn",
    "codebuddy-intl",
    "glm",
    "nous",
    "opencode-go",
    "opencode-zen",
    "opendesign-go",
];
const NO_PKCE_EXCHANGE: &[&str] = &["cline", "clinepass", "kimchi"];
const LEASE_PROVIDERS: &[&str] = &["minimax-code", "minimax-code-global"];

pub async fn get(
    Path((provider, action)): Path<Params>,
    Query(q): Query<HashMap<String, String>>,
    State(s): State<AppState>,
) -> Response {
    match action.as_str() {
        "authorize" => {
            if provider == "xiaomi-mimo" {
                let state = q
                    .get("state")
                    .cloned()
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                let kp = match crate::oauth::providers::xiaomi_mimo::generate_key_pair() {
                    Ok(v) => v,
                    Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
                let public_key = kp
                    .get("publicKey")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let private_der = kp
                    .get("privateKeyDer")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let proxy = crate::oauth::utils::server::start_xiaomi_mimo_proxy().await;
                if !proxy.success {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        &format!(
                            "Failed to start callback server: {}",
                            proxy.reason.unwrap_or_default()
                        ),
                    );
                }
                crate::oauth::utils::server::register_xiaomi_mimo_session(&state, &private_der);
                let callback = proxy.callback_url.clone().unwrap_or_default();
                let key_name = crate::oauth::providers::xiaomi_mimo::get_key_name();
                let authorize_url = crate::oauth::providers::xiaomi_mimo::build_authorize_url(
                    &public_key,
                    &callback,
                    Some(&key_name),
                );
                return Json(json!({"state": state, "authorizeUrl": authorize_url, "redirectUri": callback, "port": proxy.port})).into_response();
            }
            let redirect_uri = q
                .get("redirect_uri")
                .cloned()
                .unwrap_or_else(|| "http://localhost:8080/callback".to_string());
            let mut meta = serde_json::Map::new();
            for (k, v) in &q {
                if k != "redirect_uri" {
                    meta.insert(k.clone(), json!(v));
                }
            }
            if provider == "zed" {
                if let Ok(u) = url::Url::parse(&redirect_uri) {
                    if let Some(p) = u.port() {
                        meta.insert("nativeAppPort".into(), json!(p));
                    }
                }
            }
            // ponytail: ChatGPT saved clientId lookup (DB) dibaca langsung di sini
            // (sama seperti savedChatGptClientId asal).
            if provider == "chatgpt" && !meta.contains_key("clientId") {
                let mut known = crate::oauth::utils::server::get_chat_gpt_client_id();
                if known.is_empty() {
                    if let Ok(conns) = crate::db::repos::connectionsRepo::get_provider_connections(
                        &s.db,
                        &json!({"provider": "chatgpt"}),
                    )
                    .await
                    {
                        if let Some(c) = conns.iter().find(|c| {
                            c.get("providerSpecificData")
                                .and_then(|p| p.get("clientId"))
                                .and_then(Value::as_str)
                                .map(|id| {
                                    id.starts_with("oaiapp_")
                                        && id[7..].chars().all(|ch| {
                                            ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'
                                        })
                                })
                                .unwrap_or(false)
                        }) {
                            known = c
                                .get("providerSpecificData")
                                .and_then(|p| p.get("clientId"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                        }
                    }
                }
                if !known.is_empty() {
                    meta.insert("clientId".into(), json!(known));
                }
            }
            let meta_val = Value::Object(meta);
            match crate::oauth::providers::index::generate_auth_data(
                &provider,
                &redirect_uri,
                &meta_val,
            )
            .await
            {
                Ok(ad) => Json(auth_data_json(&ad)).into_response(),
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            }
        }
        "start-proxy" => {
            use crate::oauth::utils::server as srv;
            match provider.as_str() {
                "trae" => Json(proxy_json(&srv::start_trae_proxy().await)).into_response(),
                "windsurf" => Json(proxy_json(&srv::start_windsurf_proxy().await)).into_response(),
                "zed" => {
                    let port: u16 = q.get("native_app_port").and_then(|p| p.parse().ok()).unwrap_or(58443);
                    Json(proxy_json(&srv::start_zed_proxy(port).await)).into_response()
                }
                "xiaomi-mimo" => Json(proxy_json(&srv::start_xiaomi_mimo_proxy().await)).into_response(),
                "chatgpt" => {
                    let result = srv::start_chat_gpt_proxy().await;
                    let mut server_side = false;
                    if result.success {
                        server_side = srv::register_chat_gpt_session(
                            q.get("state").map(|x| x.as_str()).unwrap_or(""),
                            q.get("code_verifier").map(|x| x.as_str()).unwrap_or(""),
                            q.get("redirect_uri").map(|x| x.as_str()).unwrap_or(""),
                            q.get("nonce").map(|x| x.as_str()).unwrap_or(""),
                            q.get("reconnect_connection_id").map(|x| x.as_str()),
                        );
                    }
                    let mut o = proxy_json(&result);
                    o["serverSide"] = json!(server_side);
                    Json(o).into_response()
                }
                "google-ai-plan" => Json(proxy_json(&srv::start_google_ai_plan_proxy().await)).into_response(),
                "codex" | "xai" => {
                    let Some(app_port) = q.get("app_port") else {
                        return err(StatusCode::BAD_REQUEST, "Missing app_port");
                    };
                    let Ok(app_port) = app_port.parse::<u16>() else {
                        return err(StatusCode::BAD_REQUEST, "Missing app_port");
                    };
                    let result = if provider == "xai" {
                        srv::start_xai_proxy(app_port).await
                    } else {
                        srv::start_codex_proxy(app_port).await
                    };
                    let mut server_side = false;
                    if result.success {
                        if let (Some(state), Some(verifier), Some(redirect)) = (
                            q.get("state"),
                            q.get("code_verifier"),
                            q.get("redirect_uri"),
                        ) {
                            server_side = if provider == "xai" {
                                srv::register_xai_session(state, verifier, redirect)
                            } else {
                                srv::register_codex_session(state, verifier, redirect)
                            };
                        }
                    }
                    let mut o = proxy_json(&result);
                    o["serverSide"] = json!(server_side);
                    Json(o).into_response()
                }
                _ => err(StatusCode::BAD_REQUEST, "Proxy only supported for codex/xai/chatgpt/trae/windsurf/zed/xiaomi-mimo/google-ai-plan"),
            }
        }
        "poll-status" => {
            use crate::oauth::utils::server as srv;
            let Some(state) = q.get("state") else {
                return err(StatusCode::BAD_REQUEST, "Missing state");
            };
            let session = match provider.as_str() {
                "trae" => srv::get_trae_session_status(Some(state)),
                "windsurf" => srv::get_windsurf_session_status(Some(state)),
                "zed" => srv::get_zed_session_status(Some(state)),
                "xai" => srv::get_xai_session_status(state),
                "codex" => srv::get_codex_session_status(state),
                "chatgpt" => srv::get_chat_gpt_session_status(state),
                "xiaomi-mimo" => srv::get_xiaomi_mimo_session_status(state),
                "google-ai-plan" => srv::get_google_ai_plan_session_status(state),
                _ => return err(StatusCode::BAD_REQUEST, "Poll only supported for codex/xai/trae/windsurf/zed/xiaomi-mimo/google-ai-plan"),
            };
            let Some(session) = session else {
                return Json(json!({"status": "unknown"})).into_response();
            };
            if session.status != "done" && session.status != "error" {
                return Json(json!({"status": session.status})).into_response();
            }
            let payload = if provider == "google-ai-plan" || provider == "chatgpt" {
                json!({"status": session.status, "connectionId": session.connection_id, "email": session.email, "error": session.error})
            } else {
                serde_json::to_value(&session).unwrap_or(json!({"status": session.status}))
            };
            if provider == "xiaomi-mimo" {
                if session.status == "error" {
                    srv::clear_xiaomi_mimo_session(state);
                    srv::stop_xiaomi_mimo_proxy();
                }
                return Json(payload).into_response();
            }
            match provider.as_str() {
                "trae" => srv::clear_trae_session(Some(state)),
                "windsurf" => srv::clear_windsurf_session(Some(state)),
                "zed" => srv::clear_zed_session(Some(state)),
                "xai" => srv::clear_xai_session(state),
                "google-ai-plan" => srv::clear_google_ai_plan_session(state),
                "chatgpt" => srv::clear_chat_gpt_session(state),
                _ => srv::clear_codex_session(state),
            }
            Json(payload).into_response()
        }
        "stop-proxy" => {
            use crate::oauth::utils::server as srv;
            match provider.as_str() {
                "trae" => srv::stop_trae_proxy(),
                "windsurf" => srv::stop_windsurf_proxy(),
                "zed" => srv::stop_zed_proxy(),
                "xai" => srv::stop_xai_proxy(),
                "codex" => srv::stop_codex_proxy(),
                "chatgpt" => srv::stop_chat_gpt_proxy(),
                "xiaomi-mimo" => srv::stop_xiaomi_mimo_proxy(),
                "google-ai-plan" => srv::stop_google_ai_plan_proxy(),
                _ => return err(StatusCode::BAD_REQUEST, "Proxy only supported for codex/xai/trae/windsurf/zed/xiaomi-mimo/google-ai-plan"),
            }
            Json(json!({"success": true})).into_response()
        }
        "ide-status" => {
            if provider != "trae" && provider != "windsurf" {
                return err(
                    StatusCode::BAD_REQUEST,
                    "ide-status only supported for trae/windsurf",
                );
            }
            let st = crate::oauth::utils::ideDetect::detect_ide_installed(&provider).await;
            Json(json!({"installed": st.installed, "path": st.path})).into_response()
        }
        "device-code" => {
            let pid = match crate::oauth::providers::index::get_provider(&provider) {
                Ok(p) => p,
                Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            };
            if pid.flow_type() != "device_code" {
                return err(
                    StatusCode::BAD_REQUEST,
                    "Provider does not support device code flow",
                );
            }
            let auth_data =
                match crate::oauth::providers::index::generate_auth_data(&provider, "", &json!({}))
                    .await
                {
                    Ok(a) => a,
                    Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
            let mut device_options = serde_json::Map::new();
            if provider == "kiro" {
                if let Some(v) = q.get("start_url") {
                    device_options.insert("startUrl".into(), json!(v));
                }
                if let Some(v) = q.get("region") {
                    device_options.insert("region".into(), json!(v));
                }
                if let Some(v) = q.get("auth_method") {
                    device_options.insert("authMethod".into(), json!(v));
                }
            }
            let device_options = Value::Object(device_options);
            let no_pkce = NO_PKCE_DEVICE.contains(&provider.as_str());
            let challenge = if no_pkce {
                ""
            } else {
                &auth_data.code_challenge
            };
            match crate::oauth::providers::index::request_device_code(
                &provider,
                challenge,
                &device_options,
            )
            .await
            {
                Ok(mut data) => {
                    let verifier = data
                        .get("codeVerifier")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| auth_data.code_verifier.clone());
                    if let Some(obj) = data.as_object_mut() {
                        obj.insert("codeVerifier".into(), json!(verifier));
                    }
                    Json(data).into_response()
                }
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            }
        }
        "lease-status" => {
            if !LEASE_PROVIDERS.contains(&provider.as_str()) {
                return err(
                    StatusCode::BAD_REQUEST,
                    "lease-status only supported for minimax-code/minimax-code-global",
                );
            }
            let override_dir = q
                .get("data_dir")
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty());
            let data_dir = match &override_dir {
                Some(o) => std::path::PathBuf::from(o),
                None => crate::open_sse_services_minimax_code_lease::resolve_mcode_data_dir(None),
            };
            match crate::open_sse_services_minimax_code_lease::request_status(&data_dir, None).await {
                Ok(status) => {
                    let mut o = json!({"found": true, "dataDir": data_dir.display().to_string()});
                    if let Some(m) = o.as_object_mut() {
                        if let Some(s) = status.as_object() {
                            for (k, v) in s { m.insert(k.clone(), v.clone()); }
                        }
                    }
                    Json(o).into_response()
                }
                Err(e) => Json(json!({"found": false, "dataDir": data_dir.display().to_string(), "error": e.code, "message": e.message})).into_response(),
            }
        }
        _ => err(StatusCode::BAD_REQUEST, "Unknown action"),
    }
}

pub async fn post(
    Path((provider, action)): Path<Params>,
    State(s): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    match action.as_str() {
        "lease-connect" => {
            if !LEASE_PROVIDERS.contains(&provider.as_str()) {
                return err(
                    StatusCode::BAD_REQUEST,
                    "lease-connect only supported for minimax-code/minimax-code-global",
                );
            }
            let data_dir_raw = body
                .get("dataDir")
                .and_then(Value::as_str)
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty());
            let data_dir = match &data_dir_raw {
                Some(o) => std::path::PathBuf::from(o),
                None => crate::open_sse_services_minimax_code_lease::resolve_mcode_data_dir(None),
            };
            if let Err(e) =
                crate::open_sse_services_minimax_code_lease::request_lease(&data_dir, None).await
            {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error": e.message, "code": e.code})),
                )
                    .into_response();
            }
            if let Err(e) = crate::open_sse_services_minimax_code_lease::resolve_lease_endpoint(
                &data_dir,
                std::env::consts::OS,
            ) {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error": e.message, "code": e.code})),
                )
                    .into_response();
            }
            let all = match crate::db::repos::connectionsRepo::get_provider_connections(
                &s.db,
                &json!({"provider": provider}),
            )
            .await
            {
                Ok(c) => c,
                Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            };
            let existing = all.iter().find(|c| {
                c.get("authType").and_then(Value::as_str) == Some("mcode-lease")
                    && crate::open_sse_services_minimax_code_lease::resolve_mcode_data_dir(Some(c))
                        == data_dir
            });
            if let Some(existing) = existing {
                return Json(json!({"success": true, "connection": {"id": existing.get("id").cloned().unwrap_or(Value::Null), "provider": existing.get("provider").cloned().unwrap_or(Value::Null)}, "reused": true})).into_response();
            }
            let name = if provider == "minimax-code-global" {
                "MiniMax Desktop (Lease, Global)"
            } else {
                "MiniMax Desktop (Lease)"
            };
            let data = json!({
                "provider": provider, "authType": "mcode-lease", "name": name,
                "providerSpecificData": {"mcodeDataDir": data_dir.display().to_string()}, "testStatus": "active",
            });
            match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
                Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null)}})).into_response(),
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            }
        }
        "register-session" => {
            use crate::oauth::utils::server as srv;
            let state = body
                .get("state")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_default();
            if state.is_empty() {
                return err(StatusCode::BAD_REQUEST, "Missing state");
            }
            let ok = match provider.as_str() {
                "trae" => srv::register_trae_session(&state),
                "windsurf" => srv::register_windsurf_session(&state),
                "zed" => srv::register_zed_session(
                    &state,
                    body.get("codeVerifier")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    body.get("systemId").and_then(Value::as_str),
                ),
                "google-ai-plan" => srv::register_google_ai_plan_session(
                    &state,
                    body.get("codeVerifier")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    body.get("redirectUri")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    body.get("reconnectConnectionId").and_then(Value::as_str),
                ),
                _ => {
                    return err(
                        StatusCode::BAD_REQUEST,
                        "register-session only supported for trae/windsurf/zed/google-ai-plan",
                    )
                }
            };
            Json(json!({"success": ok})).into_response()
        }
        "manual-code" => {
            if provider != "xai" {
                return err(
                    StatusCode::BAD_REQUEST,
                    "Manual code only supported for xai",
                );
            }
            use crate::oauth::utils::server as srv;
            let code = body
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let state = body
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let session = srv::get_xai_session_status(&state);
            let Some(session) = session else {
                srv::clear_xai_session(&state);
                srv::stop_xai_proxy();
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "xAI OAuth session not found; restart the login flow and paste the code again",
                );
            };
            if code.is_empty() {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Missing xAI authorization code",
                );
            }
            // ponytail: SessionStatus Rust tidak membawa redirectUri/codeVerifier
            // (JS menyimpannya di sesi) — exchange memakai state saja; bila
            // provider membutuhkan verifier, exchange_tokens akan gagal eksplisit.
            let meta = json!({});
            match crate::oauth::providers::index::exchange_tokens(
                "xai", &code, "", "", &state, &meta,
            )
            .await
            {
                Ok(token_data) => {
                    let expires = token_data.get("expiresIn").and_then(Value::as_i64);
                    let mut data = token_data.clone();
                    if let Some(obj) = data.as_object_mut() {
                        obj.insert("provider".into(), json!("xai"));
                        obj.insert("authType".into(), json!("oauth"));
                        obj.insert(
                            "expiresAt".into(),
                            expires.map(|e| json!(iso_plus(e))).unwrap_or(Value::Null),
                        );
                        obj.insert("testStatus".into(), json!("active"));
                    }
                    match crate::db::repos::connectionsRepo::create_provider_connection(
                        &s.db, &data,
                    )
                    .await
                    {
                        Ok(c) => {
                            srv::clear_xai_session(&state);
                            srv::stop_xai_proxy();
                            Json(json!({"success": true, "connection": conn_summary(&c)}))
                                .into_response()
                        }
                        Err(e) => {
                            srv::clear_xai_session(&state);
                            srv::stop_xai_proxy();
                            err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string())
                        }
                    }
                }
                Err(e) => {
                    srv::clear_xai_session(&state);
                    srv::stop_xai_proxy();
                    err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string())
                }
            }
        }
        "exchange" => {
            let code = body
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let redirect_uri = body
                .get("redirectUri")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let code_verifier = body
                .get("codeVerifier")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let state = body
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let meta_in = body.get("meta").cloned().unwrap_or(json!({}));
            let system_id = body
                .get("systemId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let reconnect = body
                .get("reconnectConnectionId")
                .and_then(Value::as_str)
                .map(str::to_string);

            if provider == "xiaomi-mimo" {
                if state.is_empty() {
                    return err(StatusCode::BAD_REQUEST, "Missing state");
                }
                let session = crate::oauth::utils::server::get_xiaomi_mimo_session_status(&state);
                let done = session
                    .as_ref()
                    .map(|se| se.status == "done" && se.result.is_some())
                    .unwrap_or(false);
                if !done {
                    let msg = session.and_then(|se| se.error).unwrap_or_else(|| {
                        "OAuth session not completed. Please restart the login flow.".into()
                    });
                    return err(StatusCode::BAD_REQUEST, &msg);
                }
                let result = session.unwrap().result.unwrap_or(json!({}));
                let uid = result
                    .get("uid")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                // passToken sesi akun dari cookie store MiMo Desktop (model
                // Preview eksklusif Desktop hanya hidup di sana) — persis asal:
                // gagal baca = null, login tetap lanjut.
                let desktop_pt =
                    crate::open_sse_executors::mimo_account::read_desktop_pass_token().await;
                let data = json!({
                    "provider": "xiaomi-mimo", "authType": "oauth",
                    "accessToken": result.get("accessToken").cloned().unwrap_or(Value::Null),
                    "refreshToken": Value::Null,
                    "expiresAt": iso_plus(365 * 24 * 60 * 60),
                    "email": uid.as_ref().map(|u| json!(format!("{u}@xiaomi"))),
                    "displayName": uid.as_ref().map(|u| format!("Xiaomi {u}")).unwrap_or_else(|| "Xiaomi MiMo".into()),
                    "providerSpecificData": {
                        "uid": uid, "baseUrl": result.get("baseUrl").cloned().unwrap_or(json!("https://api.xiaomimimo.com/v1")),
                        "authMethod": "oauth",
                        "mimoPassToken": desktop_pt.as_ref().map(|p| json!(p.pass_token)).unwrap_or(Value::Null),
                        "mimoUserId": desktop_pt.as_ref().and_then(|p| p.user_id.as_deref()).map(|v| json!(v)).unwrap_or(Value::Null),
                        "mimoCUserId": desktop_pt.as_ref().and_then(|p| p.c_user_id.as_deref()).map(|v| json!(v)).unwrap_or(Value::Null),
                    },
                    "testStatus": "active",
                });
                crate::oauth::utils::server::clear_xiaomi_mimo_session(&state);
                crate::oauth::utils::server::stop_xiaomi_mimo_proxy();
                return match crate::db::repos::connectionsRepo::create_provider_connection(
                    &s.db, &data,
                )
                .await
                {
                    Ok(c) => Json(json!({"success": true, "connection": conn_summary(&c)}))
                        .into_response(),
                    Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
            }

            if provider == "trae" || provider == "windsurf" {
                let token = code.trim().to_string();
                if token.is_empty() {
                    return err(StatusCode::BAD_REQUEST, "Missing token or callback URL");
                }
                let token_data = match crate::oauth::providers::index::exchange_tokens(
                    &provider,
                    &token,
                    "",
                    "",
                    &state,
                    &json!({}),
                )
                .await
                {
                    Ok(t) => t,
                    Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
                let expires = token_data.get("expiresIn").and_then(Value::as_i64);
                let mut data = token_data.clone();
                if let Some(obj) = data.as_object_mut() {
                    obj.insert("provider".into(), json!(provider.clone()));
                    obj.insert(
                        "authType".into(),
                        json!(if provider == "windsurf" {
                            "api_key"
                        } else {
                            "oauth"
                        }),
                    );
                    obj.insert(
                        "expiresAt".into(),
                        expires.map(|e| json!(iso_plus(e))).unwrap_or(Value::Null),
                    );
                    obj.insert("testStatus".into(), json!("active"));
                }
                return match crate::db::repos::connectionsRepo::create_provider_connection(
                    &s.db, &data,
                )
                .await
                {
                    Ok(c) => Json(json!({"success": true, "connection": conn_summary(&c)}))
                        .into_response(),
                    Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
            }

            let is_raw_jwt = code.starts_with("eyJ") && code.contains('.');
            // ChatGPT SIWC: verifier/nonce dari sesi server (bukan client)
            if provider == "chatgpt" && !is_raw_jwt {
                let session = if state.is_empty() {
                    None
                } else {
                    crate::oauth::utils::server::get_chat_gpt_session_status(&state)
                };
                let Some(session) = session else {
                    return err(StatusCode::BAD_REQUEST, "This ChatGPT sign-in expired or was already completed. Start sign-in again.");
                };
                if session.status == "done" {
                    return Json(json!({"success": true, "connection": {"id": session.connection_id, "provider": provider, "email": session.email}})).into_response();
                }
                if code.is_empty() {
                    return err(StatusCode::BAD_REQUEST, "No authorization code received");
                }
                let mut meta = meta_in.clone();
                if let Some(cid) = meta_in
                    .get("clientId")
                    .and_then(Value::as_str)
                    .filter(|x| !x.is_empty())
                {
                    crate::oauth::utils::server::remember_chat_gpt_client_id(cid);
                }
                if let Some(m) = meta.as_object_mut() {
                    if !m.contains_key("clientId") {
                        let known = crate::oauth::utils::server::get_chat_gpt_client_id();
                        if !known.is_empty() {
                            m.insert("clientId".into(), json!(known));
                        }
                    }
                }
                // Nonce/verifier/redirect WAJIB dari sesi server-side
                // (bukan nilai client): sesi mentah diambil di sini dan
                // hanya dipakai lokal untuk panggilan exchange.
                let (eff_redirect, eff_verifier) =
                    match crate::oauth::utils::server::get_chat_gpt_session_raw(&state) {
                        Some(raw) => {
                            if let Some(m) = meta.as_object_mut() {
                                m.insert(
                                    "nonce".into(),
                                    json!(raw.nonce.clone().unwrap_or_default()),
                                );
                            }
                            (raw.redirect_uri.clone(), raw.code_verifier.clone())
                        }
                        None => (redirect_uri.clone(), code_verifier.clone()),
                    };
                let token_data = match crate::oauth::providers::index::exchange_tokens(
                    &provider,
                    &code,
                    &eff_redirect,
                    &eff_verifier,
                    &state,
                    &meta,
                )
                .await
                {
                    Ok(t) => t,
                    Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
                let expires = token_data.get("expiresIn").and_then(Value::as_i64);
                let inactive = token_data.get("isActive").and_then(Value::as_bool) == Some(false);
                let mut data = token_data.clone();
                if let Some(obj) = data.as_object_mut() {
                    obj.insert("provider".into(), json!(provider.clone()));
                    obj.insert("authType".into(), json!("oauth"));
                    obj.insert(
                        "expiresAt".into(),
                        expires.map(|e| json!(iso_plus(e))).unwrap_or(Value::Null),
                    );
                    obj.insert(
                        "testStatus".into(),
                        json!(if inactive { "unavailable" } else { "active" }),
                    );
                }
                return match save_oauth_connection(&s.db, &provider, &data, reconnect.as_deref())
                    .await
                {
                    Ok(c) => Json(json!({"success": true, "connection": conn_summary(&c)}))
                        .into_response(),
                    Err(e) => {
                        let status = if e.starts_with("RECONNECT_NOT_FOUND") {
                            StatusCode::NOT_FOUND
                        } else {
                            StatusCode::INTERNAL_SERVER_ERROR
                        };
                        err(status, &e.trim_start_matches("RECONNECT_NOT_FOUND:"))
                    }
                };
            }

            if is_raw_jwt {
                let info = crate::oauth::providerHelpers::extract_codex_account_info(&code);
                let direct =
                    crate::oauth::providerHelpers::decode_jwt_payload(&code).unwrap_or(json!({}));
                let account_id = info.chatgpt_account_id.or_else(|| {
                    direct
                        .get("account_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                let plan_type = info.chatgpt_plan_type.or_else(|| {
                    direct
                        .get("plan_type")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                let email = info.email.or_else(|| {
                    direct
                        .get("email")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                let mut psd = json!({"authMethod": "access_token"});
                if let Some(a) = &account_id {
                    psd["chatgptAccountId"] = json!(a);
                }
                if let Some(p) = &plan_type {
                    psd["chatgptPlanType"] = json!(p);
                }
                let data = json!({
                    "provider": provider, "authType": "access_token", "accessToken": code,
                    "email": email, "providerSpecificData": psd, "testStatus": "active",
                });
                return match crate::db::repos::connectionsRepo::create_provider_connection(
                    &s.db, &data,
                )
                .await
                {
                    Ok(c) => Json(json!({"success": true, "connection": conn_summary(&c)}))
                        .into_response(),
                    Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
                };
            }

            let no_pkce_ok = NO_PKCE_EXCHANGE.contains(&provider.as_str());
            if code.is_empty()
                || redirect_uri.is_empty()
                || (code_verifier.is_empty() && !no_pkce_ok)
            {
                return err(StatusCode::BAD_REQUEST, "Missing required fields");
            }
            let mut meta = meta_in.clone();
            if let Some(sid) = &system_id {
                if let Some(m) = meta.as_object_mut() {
                    m.insert("systemId".into(), json!(sid));
                }
            }
            let token_data = match crate::oauth::providers::index::exchange_tokens(
                &provider,
                &code,
                &redirect_uri,
                &code_verifier,
                &state,
                &meta,
            )
            .await
            {
                Ok(t) => t,
                Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            };
            let expires = token_data.get("expiresIn").and_then(Value::as_i64);
            let mut data = token_data.clone();
            if let Some(obj) = data.as_object_mut() {
                obj.insert("provider".into(), json!(provider.clone()));
                obj.insert("authType".into(), json!("oauth"));
                obj.insert(
                    "expiresAt".into(),
                    expires.map(|e| json!(iso_plus(e))).unwrap_or(Value::Null),
                );
                obj.insert("testStatus".into(), json!("active"));
            }
            match save_oauth_connection(&s.db, &provider, &data, reconnect.as_deref()).await {
                Ok(c) => {
                    Json(json!({"success": true, "connection": conn_summary(&c)})).into_response()
                }
                Err(e) => {
                    let status = if e.starts_with("RECONNECT_NOT_FOUND") {
                        StatusCode::NOT_FOUND
                    } else {
                        StatusCode::INTERNAL_SERVER_ERROR
                    };
                    err(status, &e.trim_start_matches("RECONNECT_NOT_FOUND:"))
                }
            }
        }
        "poll" => {
            let device_code = body
                .get("deviceCode")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if device_code.is_empty() {
                return err(StatusCode::BAD_REQUEST, "Missing device code");
            }
            let code_verifier = body
                .get("codeVerifier")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let extra = body.get("extraData").cloned().unwrap_or(json!({}));
            let reconnect = body
                .get("reconnectConnectionId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let no_pkce = NO_PKCE_POLL.contains(&provider.as_str());
            let result = if no_pkce || provider == "kiro" {
                crate::oauth::providers::index::poll_for_token(&provider, &device_code, "", &extra)
                    .await
            } else if provider == "qoder" || provider == "qoder-cn" {
                if code_verifier.is_empty() {
                    return err(StatusCode::BAD_REQUEST, "Missing code verifier");
                }
                crate::oauth::providers::index::poll_for_token(
                    &provider,
                    &device_code,
                    &code_verifier,
                    &extra,
                )
                .await
            } else {
                if code_verifier.is_empty() {
                    return err(StatusCode::BAD_REQUEST, "Missing code verifier");
                }
                crate::oauth::providers::index::poll_for_token(
                    &provider,
                    &device_code,
                    &code_verifier,
                    &json!({}),
                )
                .await
            };
            let result = match result {
                Ok(r) => r,
                Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
            };
            if result.get("success").and_then(Value::as_bool) == Some(true) {
                let provider_id = if provider == "kimi-coding" {
                    "kimi".to_string()
                } else {
                    provider.clone()
                };
                let tokens = result.get("tokens").cloned().unwrap_or(json!({}));
                let expires = tokens.get("expiresIn").and_then(Value::as_i64);
                let mut data = tokens.clone();
                if let Some(obj) = data.as_object_mut() {
                    obj.insert("provider".into(), json!(provider_id.clone()));
                    obj.insert("authType".into(), json!("oauth"));
                    obj.insert(
                        "expiresAt".into(),
                        expires.map(|e| json!(iso_plus(e))).unwrap_or(Value::Null),
                    );
                    obj.insert("testStatus".into(), json!("active"));
                }
                return match save_oauth_connection(&s.db, &provider_id, &data, reconnect.as_deref()).await {
                    Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null)}})).into_response(),
                    Err(e) => {
                        let status = if e.starts_with("RECONNECT_NOT_FOUND") { StatusCode::NOT_FOUND } else { StatusCode::INTERNAL_SERVER_ERROR };
                        err(status, &e.trim_start_matches("RECONNECT_NOT_FOUND:"))
                    }
                };
            }
            let error = result.get("error").cloned().unwrap_or(Value::Null);
            let is_pending = result.get("pending").and_then(Value::as_bool) == Some(true)
                || error.as_str() == Some("authorization_pending")
                || error.as_str() == Some("slow_down");
            let mut o = json!({
                "success": false,
                "error": error,
                "errorDescription": result.get("errorDescription").cloned().unwrap_or(Value::Null),
                "pending": is_pending,
            });
            if result.get("fatal").and_then(Value::as_bool) == Some(true) {
                o["fatal"] = json!(true);
            }
            Json(o).into_response()
        }
        _ => err(StatusCode::BAD_REQUEST, "Unknown action"),
    }
}

fn save_error(e: String) -> Response {
    let status = if e.starts_with("RECONNECT_NOT_FOUND") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    err(status, &e.trim_start_matches("RECONNECT_NOT_FOUND:"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dynoauth_lists() {
        assert!(NO_PKCE_DEVICE.contains(&"kiro"));
        assert!(LEASE_PROVIDERS.contains(&"minimax-code"));
    }
}
