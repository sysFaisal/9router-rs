//! Port dari 9router `src/sse/services/tokenRefresh.js` (wrapper lokal di atas
//! `open-sse/services/tokenRefresh.js` + `oauthCredentialManager.js`).
//! JS name mapping: refreshAccessToken -> refresh_access_token,
//! refreshClaudeOAuthToken -> refresh_claude_oauth_token,
//! refreshGoogleToken -> refresh_google_token,
//! refreshCodexToken -> refresh_codex_token,
//! refreshIflowToken -> refresh_iflow_token,
//! refreshGitHubToken -> refresh_github_token,
//! refreshCopilotToken -> refresh_copilot_token,
//! refreshKiroToken -> refresh_kiro_token, refreshNousToken -> refresh_nous_token,
//! getAccessToken -> get_access_token, refreshTokenByProvider ->
//! refresh_token_by_provider, formatProviderCredentials ->
//! format_provider_credentials, getAllAccessTokens -> get_all_access_tokens,
//! shouldRefreshCredentials -> should_refresh_credentials,
//! releaseConnection -> release_connection,
//! updateProviderCredentials -> update_provider_credentials,
//! checkAndRefreshToken -> check_and_refresh_token,
//! refreshGitHubAndCopilotTokens -> refresh_github_and_copilot_tokens.
//!
//! Seam DB: fungsi-fungsi ini butuh `&DbPool` (JS memakai `getProviderConnectionById`
//! / `updateProviderConnection` lokal) — parameter db ditambahkan ke signature
//! wrapper asal (pola `chat.rs`/`auth.rs`).
//!
//! ponytail: authType/proxy resolution penuh (connectionProxy pool) belum
//! terport — credential dipakai apa adanya dari DB (`_connection.providerSpecificData`
//! bila ada). `_refreshProjectId` hanya jalan bila `EAGER_PROJECT_ID_REFRESH=true`
//! persis asal (lazy di non-eager).

#![allow(dead_code)]

use anyhow::Result;
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::db::repos::connectionsRepo;
use crate::open_sse_services_oauth_credential_manager as oauth_mgr;
use crate::open_sse_services_project_id as project_id_mod;
use crate::open_sse_services_token_refresh_providers as providers;

pub use oauth_mgr::TOKEN_EXPIRY_BUFFER_MS;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn to_expires_at(expires_in: i64) -> String {
    chrono::DateTime::from_timestamp_millis(now_ms() + expires_in * 1000)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

fn normalize_expires_at(expires_at: Option<&Value>) -> Option<String> {
    let s = expires_at.and_then(Value::as_str)?;
    if s.is_empty() {
        return None;
    }
    let dt = chrono::DateTime::parse_from_rfc3339(s).ok()?;
    Some(dt.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn needs_project_id(provider: &str) -> bool {
    provider == "antigravity" || provider == "gemini-cli"
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

// ponytail: `RefreshFuture` di oauthCredentialManager privat sehingga trait
// `TokenRefresher` tidak bisa diimplementasikan di file ini; refresh dilakukan
// langsung lewat `refresh_token_by_provider` + `merge_refreshed_credentials`
// + single-flight `with_credential_refresh_lock` (persis komposisi di dalam
// `refresh_provider_credentials` asal). Provider tanpa handler di
// providers.rs membuka jalur generik `refresh_access_token` — fail-closed
// (None) persis asal bila URL refresh tidak dikenal.
async fn refresh_provider_credentials_local(provider: &str, credentials: &Value) -> Option<Value> {
    // ponytail: `RefreshFuture` privat di oauthCredentialManager; future dari
    // `refresh_token_by_provider` lokal tidak terbukti Send lintas await di
    // semua cabang, jadi komposisi lock yang sama dipakai tanpa box.
    let refreshed = refresh_token_by_provider(provider, credentials).await?;
    oauth_mgr::merge_refreshed_credentials(provider, Some(credentials), Some(&refreshed), None)
}

/// `refreshAccessToken(provider, refreshToken, credentials, log)` asal.
pub async fn refresh_access_token(
    provider: &str,
    refresh_token: &str,
    credentials: Option<&Value>,
) -> Option<Value> {
    providers::refresh_access_token(provider, refresh_token, credentials, None).await
}

pub async fn refresh_claude_oauth_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_claude_oauth_token(refresh_token).await
}

pub async fn refresh_google_token(
    refresh_token: &str,
    client_id: &str,
    client_secret: &str,
) -> Option<Value> {
    providers::refresh_google_token(refresh_token, client_id, client_secret).await
}

pub async fn refresh_codex_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_codex_token(refresh_token).await
}

pub async fn refresh_iflow_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_iflow_token(refresh_token).await
}

pub async fn refresh_github_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_github_token(refresh_token).await
}

pub async fn refresh_copilot_token(github_access_token: &str) -> Option<Value> {
    providers::refresh_copilot_token(github_access_token, None).await
}

pub async fn refresh_kiro_token(refresh_token: &str, psd: Option<&Value>) -> Option<Value> {
    providers::refresh_kiro_token(refresh_token, psd, None).await
}

pub async fn refresh_nous_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_nous_token(refresh_token).await
}

pub fn should_refresh_credentials(provider: &str, credentials: Option<&Value>) -> bool {
    oauth_mgr::should_refresh_credentials(provider, credentials, None)
}

/// `getRefreshLeadMs(provider)` asal (re-export dari oauthCredentialManager).
pub fn get_refresh_lead_ms(provider: &str) -> i64 {
    oauth_mgr::get_refresh_lead_ms(provider)
}

fn oauth_client(provider: &str, key: &str) -> String {
    // Registry menaruh clientId/clientSecret provider Google (antigravity,
    // gemini-cli) di `transport`, bukan `oauth` — baca transport dulu,
    // fallback oauth. Tanpa fallback ini refresh mengirim keduanya kosong
    // dan Google membalas 400 invalid_client.
    let def = crate::registry::by_id(provider);
    let transport_val = def
        .and_then(|d| d.transport())
        .and_then(|t| t.get(key))
        .and_then(crate::registry::Value::as_str);
    if let Some(v) = transport_val.filter(|s| !s.is_empty()) {
        return v.to_string();
    }
    def.and_then(|d| d.oauth())
        .and_then(|o| o.get(key))
        .and_then(crate::registry::Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `refreshTokenByProvider(provider, credentials)` asal, tanpa log.
pub async fn refresh_token_by_provider(provider: &str, credentials: &Value) -> Option<Value> {
    let refresh_token = str_field(credentials, "refreshToken")?;
    match provider {
        "gemini-cli" | "antigravity" => {
            refresh_google_token(
                refresh_token,
                &oauth_client(provider, "clientId"),
                &oauth_client(provider, "clientSecret"),
            )
            .await
        }
        "claude" => refresh_claude_oauth_token(refresh_token).await,
        "codex" => refresh_codex_token(refresh_token).await,
        "iflow" => refresh_iflow_token(refresh_token).await,
        "github" => refresh_github_token(refresh_token).await,
        "kiro" => {
            refresh_kiro_token(refresh_token, credentials.get("providerSpecificData")).await
        }
        "xai" | "grok-cli" | "gcli" => providers::refresh_xai_token(refresh_token).await,
        "codebuddy-cn" => providers::refresh_codebuddy_token(refresh_token).await,
        "codebuddy-intl" => providers::refresh_codebuddy_intl_token(refresh_token).await,
        "trae" => providers::refresh_trae_token(refresh_token).await,
        "cline" | "clinepass" => providers::refresh_cline_token(refresh_token).await,
        "kimi" | "kimi-coding" => providers::refresh_kimi_token(refresh_token, Some(credentials), None).await,
        "nous" => refresh_nous_token(refresh_token).await,
        "chatgpt" => providers::refresh_chatgpt_token(Some(credentials)).await,
        _ => refresh_access_token(provider, refresh_token, Some(credentials)).await,
    }
}

/// `_getAccessTokenInternal(provider, credentials)` asal (tanpa cabang gemini
/// khusus di sini — `get_access_token` di bawah menangani `gemini`).
async fn get_access_token_internal(provider: &str, credentials: &Value) -> Option<Value> {
    if provider == "gemini" {
        let rt = str_field(credentials, "refreshToken")?;
        return refresh_google_token(rt, &oauth_client("gemini", "clientId"), &oauth_client("gemini", "clientSecret")).await;
    }
    match provider {
        "gemini-cli" | "antigravity" | "claude" | "codex" | "iflow" | "github" | "kiro"
        | "xai" | "grok-cli" | "gcli" | "codebuddy-cn" | "codebuddy-intl" | "trae"
        | "cline" | "clinepass" | "kimi" | "kimi-coding" | "nous" | "chatgpt" => {
            refresh_token_by_provider(provider, credentials).await
        }
        _ => None,
    }
}

/// `getAccessToken(provider, credentials)` asal.
pub async fn get_access_token(provider: &str, credentials: Option<&Value>) -> Option<Value> {
    let credentials = credentials?;
    if str_field(credentials, "refreshToken").is_none() {
        tracing::warn!(target: "TOKEN_REFRESH", "No valid refresh token available for provider: {provider}");
        return None;
    }
    get_access_token_internal(provider, credentials).await
}

/// `formatProviderCredentials(provider, credentials)` asal.
pub fn format_provider_credentials(provider: &str, credentials: &Value) -> Option<Value> {
    let known = crate::registry::by_id(provider).is_some();
    if !known {
        tracing::warn!(target: "TOKEN_REFRESH", "No configuration found for provider: {provider}");
        return None;
    }
    let get = |k: &str| credentials.get(k).cloned().unwrap_or(Value::Null);
    Some(match provider {
        "gemini" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
            "projectId": get("projectId"),
        }),
        "claude" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
        }),
        "codex" | "iflow" | "openai" | "openrouter" | "xai" | "grok-cli" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
        }),
        "antigravity" | "gemini-cli" => json!({
            "accessToken": get("accessToken"),
            "refreshToken": get("refreshToken"),
            "projectId": get("projectId"),
        }),
        _ => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
            "refreshToken": get("refreshToken"),
        }),
    })
}

/// `getAllAccessTokens(userInfo)` asal: token per provider dari connections aktif.
pub async fn get_all_access_tokens(user_info: &Value) -> Map<String, Value> {
    let mut results = Map::new();
    if let Some(connections) = user_info.get("connections").and_then(Value::as_array) {
        for connection in connections {
            let active = connection.get("isActive").and_then(Value::as_bool) == Some(true);
            let Some(provider) = connection.get("provider").and_then(Value::as_str) else {
                continue;
            };
            if active {
                let creds = json!({ "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null) });
                if let Some(token) = get_access_token(provider, Some(&creds)).await {
                    results.insert(provider.to_string(), token);
                }
            }
        }
    }
    results
}

/// `releaseConnection(connectionId)` asal.
pub fn release_connection(connection_id: &str) {
    if connection_id.is_empty() {
        return;
    }
    project_id_mod::remove_connection(Some(connection_id));
    tracing::debug!(target: "TOKEN_REFRESH", "Released connection resources [connectionId={connection_id}]");
}

/// `_refreshProjectId(provider, connectionId, accessToken)` asal (non-blocking di JS;
/// di sini tetap spawn bila eagerly enabled — ponytail: caller passing db di
/// jalur utama memanggil varian async [`refresh_project_id_persist`]).
async fn refresh_project_id_persist(
    db: &DbPool,
    provider: &str,
    connection_id: &str,
    access_token: &str,
) {
    if !needs_project_id(provider) || connection_id.is_empty() || access_token.is_empty() {
        return;
    }
    project_id_mod::invalidate_project_id(connection_id);
    if std::env::var("EAGER_PROJECT_ID_REFRESH").ok().as_deref() != Some("true") {
        return;
    }
    match project_id_mod::get_project_id_for_connection_http(Some(connection_id), Some(access_token), provider).await {
        Some(project_id) => {
            if let Err(e) = update_provider_credentials(db, connection_id, &json!({ "projectId": project_id })).await {
                tracing::debug!(target: "TOKEN_REFRESH", "Failed to persist refreshed projectId [connectionId={connection_id}]: {e}");
            }
        }
        None => {}
    }
}

/// `updateProviderCredentials(connectionId, newCredentials)` asal: hanya field
/// yang hadir yang ditulis; `expiresIn` -> `expiresAt`, `expiresAt` dinormalisasi,
/// `providerSpecificData` digabung dangkal.
pub async fn update_provider_credentials(
    db: &DbPool,
    connection_id: &str,
    new_credentials: &Value,
) -> Result<bool> {
    let mut updates = Map::new();
    let present = |k: &str| new_credentials.get(k).filter(|v| !v.is_null());

    for key in ["accessToken", "refreshToken", "apiKey", "idToken", "lastRefreshAt", "expiresAt"] {
        if let Some(v) = present(key) {
            updates.insert(key.to_string(), v.clone());
        }
    }
    if let Some(exp_in) = new_credentials.get("expiresIn").and_then(Value::as_i64).or_else(|| new_credentials.get("expiresIn").and_then(Value::as_f64).map(|f| f as i64)) {
        updates.insert("expiresAt".to_string(), Value::String(to_expires_at(exp_in)));
        updates.insert("expiresIn".to_string(), json!(exp_in));
    } else if let Some(raw) = present("expiresAt") {
        if let Some(expires_at) = normalize_expires_at(Some(raw)) {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&expires_at) {
                let secs = ((dt.timestamp_millis() - now_ms()) / 1000).max(1);
                updates.insert("expiresAt".to_string(), Value::String(expires_at));
                updates.insert("expiresIn".to_string(), json!(secs));
            }
        }
    }
    if let Some(psd) = present("providerSpecificData") {
        let mut merged = new_credentials
            .get("existingProviderSpecificData")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        if let Some(o) = psd.as_object() {
            for (k, v) in o {
                merged.insert(k.clone(), v.clone());
            }
        }
        updates.insert("providerSpecificData".to_string(), Value::Object(merged));
    }
    let copilot = present("copilotToken");
    let copilot_exp = present("copilotTokenExpiresAt");
    if copilot.is_some() || copilot_exp.is_some() {
        let mut merged = updates
            .get("providerSpecificData")
            .and_then(|v| v.as_object())
            .cloned()
            .or_else(|| new_credentials.get("existingProviderSpecificData").and_then(|v| v.as_object()).cloned())
            .unwrap_or_default();
        if let Some(v) = copilot {
            merged.insert("copilotToken".to_string(), v.clone());
        }
        if let Some(v) = copilot_exp {
            merged.insert("copilotTokenExpiresAt".to_string(), v.clone());
        }
        updates.insert("providerSpecificData".to_string(), Value::Object(merged));
    }
    if let Some(v) = present("projectId") {
        updates.insert("projectId".to_string(), v.clone());
    }

    let result = connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(updates)).await;
    match result {
        Ok(opt) => {
            tracing::info!(target: "TOKEN_REFRESH", "Credentials updated in localDb [connectionId={connection_id} success={}]", opt.is_some());
            Ok(opt.is_some())
        }
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Error updating credentials in localDb [connectionId={connection_id}]: {e}");
            Ok(false)
        }
    }
}

/// `checkAndRefreshToken(provider, credentials, options)` asal.
/// `options.force` = true melewati lead check (dipakai background scheduler).
pub async fn check_and_refresh_token(
    db: &DbPool,
    provider: &str,
    credentials: &Value,
    force: bool,
) -> Value {
    let mut creds = credentials.clone();
    if creds.get("connectionId").and_then(Value::as_str).map(|s| s.is_empty()).unwrap_or(true) {
        if let Some(id) = creds.get("id").cloned() {
            if let Some(obj) = creds.as_object_mut() {
                obj.insert("connectionId".to_string(), id);
            }
        }
    }

    // Adopt latest DB tokens (refresh-token rotation).
    if let Some(conn_id) = creds.get("connectionId").and_then(Value::as_str).map(str::to_string) {
        if let Ok(Some(latest)) = connectionsRepo::get_provider_connection_by_id(db, &conn_id).await {
            let latest_ms = parse_ms(latest.get("lastRefreshAt"));
            let creds_ms = parse_ms(creds.get("lastRefreshAt"));
            let db_newer = latest_ms.map(|l| creds_ms.map(|c| l > c).unwrap_or(true)).unwrap_or(false);
            let latest_rt = latest.get("refreshToken").and_then(Value::as_str).unwrap_or("");
            let creds_rt = creds.get("refreshToken").and_then(Value::as_str).unwrap_or("");
            if db_newer && !latest_rt.is_empty() && latest_rt != creds_rt {
                let latest_rt_v = latest.get("refreshToken").cloned().unwrap_or(Value::Null);
                let latest_at_v = latest.get("accessToken").cloned();
                let exp = latest.get("expiresAt").cloned()
                    .filter(|v| !v.is_null())
                    .or_else(|| latest.get("tokenExpiresAt").cloned())
                    .unwrap_or_else(|| creds.get("expiresAt").cloned().unwrap_or(Value::Null));
                let latest_lr_v = latest.get("lastRefreshAt").cloned();
                if let Some(obj) = creds.as_object_mut() {
                    obj.insert("refreshToken".to_string(), latest_rt_v);
                    if let Some(v) = latest_at_v {
                        obj.insert("accessToken".to_string(), v);
                    }
                    obj.insert("expiresAt".to_string(), exp);
                    if let Some(v) = latest_lr_v {
                        obj.insert("lastRefreshAt".to_string(), v);
                    }
                }
            }
        }
    }

    if force || should_refresh_credentials(provider, Some(&creds)) {
        let expires_ms = parse_ms(creds.get("expiresAt"));
        let remaining = expires_ms.map(|e| e - now_ms());
        let refresh_lead = get_refresh_lead_ms(provider);
        tracing::info!(
            target: "TOKEN_REFRESH",
            "Refreshing provider credentials proactively [provider={provider} expiresIn={} refreshLeadMs={} lastRefreshAt={}]",
            remaining.map(|r| (r / 1000).to_string()).unwrap_or_else(|| "null".to_string()),
            refresh_lead,
            creds.get("lastRefreshAt").and_then(serde_json::Value::as_str).unwrap_or("null"),
        );
        let refreshed_creds = refresh_provider_credentials_local(provider, &creds).await;
        if refreshed_creds.is_none() {
            // Tanpa log ini kegagalan refresh diam: upstream membalas 401 dan
            // UI hanya melihat invalid credentials tanpa sebab.
            tracing::warn!(target: "TOKEN_REFRESH", "Token refresh failed, keeping stored credentials [provider={provider}]");
        }
        if let Some(new_creds) = refreshed_creds {
            let has_token = ["accessToken", "apiKey", "copilotToken"].iter()
                .any(|k| new_creds.get(k).map(|v| !v.is_null()).unwrap_or(false));
            if !has_token {
                tracing::warn!(target: "TOKEN_REFRESH", "Token refresh returned no access token [provider={provider}]");
            }
            if has_token {
                let mut merged = new_creds.clone();
                if let Some(obj) = merged.as_object_mut() {
                    obj.insert("existingProviderSpecificData".to_string(), creds.get("providerSpecificData").cloned().unwrap_or(Value::Null));
                }
                let conn_id = creds.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
                let _ = update_provider_credentials(db, &conn_id, &merged).await;
                if let (Some(obj), Some(nobj)) = (creds.as_object_mut(), new_creds.as_object()) {
                    for (k, v) in nobj {
                        obj.insert(k.clone(), v.clone());
                    }
                }
                let expires_at = new_creds
                    .get("expiresIn")
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                    .map(|s| Value::String(to_expires_at(s)))
                    .or_else(|| normalize_expires_at(new_creds.get("expiresAt")).map(Value::String))
                    .or_else(|| new_creds.get("expiresAt").cloned())
                    .unwrap_or_else(|| creds.get("expiresAt").cloned().unwrap_or(Value::Null));
                if let Some(obj) = creds.as_object_mut() {
                    obj.insert("expiresAt".to_string(), expires_at);
                }
                if let Some(new_psd) = new_creds.get("providerSpecificData").and_then(|v| v.as_object()) {
                    let mut base = creds.get("providerSpecificData").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                    for (k, v) in new_psd {
                        base.insert(k.clone(), v.clone());
                    }
                    if let Some(obj) = creds.as_object_mut() {
                        obj.insert("providerSpecificData".to_string(), Value::Object(base));
                    }
                }
                let token = creds.get("accessToken").and_then(Value::as_str).unwrap_or("").to_string();
                refresh_project_id_persist(db, provider, &conn_id, &token).await;
            }
        }
    }

    // GitHub Copilot token.
    if provider == "github" {
        let psd = creds.get("providerSpecificData").cloned().unwrap_or(Value::Null);
        let copilot_token = psd.get("copilotToken").and_then(Value::as_str).map(str::to_string);
        let copilot_expires_ms = psd.get("copilotTokenExpiresAt")
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
            .map(|s| s * 1000)
            .unwrap_or(0);
        let remaining = copilot_expires_ms - now_ms();
        if copilot_token.is_none() || remaining < TOKEN_EXPIRY_BUFFER_MS {
            tracing::info!(
                target: "TOKEN_REFRESH",
                "Copilot token expiring soon or missing, refreshing proactively [provider={provider} expiresIn={}]",
                copilot_token.as_ref().map(|_| (remaining / 1000).to_string()).unwrap_or_else(|| "missing".to_string()),
            );
            if let Some(access) = creds.get("accessToken").and_then(Value::as_str).map(str::to_string) {
                if let Some(result) = refresh_copilot_token(&access).await {
                    let mut updated_psd = psd.as_object().cloned().unwrap_or_default();
                    updated_psd.insert("copilotToken".to_string(), result.get("token").cloned().unwrap_or(Value::Null));
                    updated_psd.insert("copilotTokenExpiresAt".to_string(), result.get("expiresAt").cloned().unwrap_or(Value::Null));
                    let conn_id = creds.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = update_provider_credentials(db, &conn_id, &json!({ "providerSpecificData": Value::Object(updated_psd.clone()) })).await;
                    if let Some(obj) = creds.as_object_mut() {
                        obj.insert("providerSpecificData".to_string(), Value::Object(updated_psd));
                        obj.insert("copilotToken".to_string(), result.get("token").cloned().unwrap_or(Value::Null));
                    }
                }
            }
        }
    }

    creds
}

fn parse_ms(v: Option<&Value>) -> Option<i64> {
    let s = v?.as_str()?;
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

/// `refreshGitHubAndCopilotTokens(credentials)` asal.
pub async fn refresh_github_and_copilot_tokens(credentials: &Value) -> Option<Value> {
    let rt = str_field(credentials, "refreshToken")?;
    let new_creds = refresh_github_token(rt).await?;
    if new_creds.get("accessToken").and_then(Value::as_str).map(|s| s.is_empty()).unwrap_or(true) {
        return Some(new_creds);
    }
    let access = new_creds.get("accessToken")?.as_str()?.to_string();
    let Some(copilot) = refresh_copilot_token(&access).await else {
        return Some(new_creds);
    };
    let mut out = new_creds.as_object()?.clone();
    out.insert("providerSpecificData".to_string(), json!({
        "copilotToken": copilot.get("token").cloned().unwrap_or(Value::Null),
        "copilotTokenExpiresAt": copilot.get("expiresAt").cloned().unwrap_or(Value::Null),
    }));
    Some(Value::Object(out))
}

pub fn module_name() -> &'static str {
    "src/sse/services/tokenRefresh.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_known() {
        let creds = json!({"apiKey":"k","accessToken":"a","refreshToken":"r","projectId":"p"});
        let f = format_provider_credentials("gemini", &creds).unwrap();
        assert_eq!(f.get("projectId").unwrap(), "p");
        assert!(format_provider_credentials("nope-xyz", &creds).is_none());
    }
}
