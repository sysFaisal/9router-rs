//! Port dari 9router `src/app/api/cli-tools/antigravity-mitm/route.js` (1:1).
//! GET status penuh, POST start, DELETE stop, PATCH enable/disable DNS + trust-cert.
//! Server jalan in-process dari `manager::start_server` (`tokio::spawn(server::run_server)`);
//! route meneruskan error apa adanya (bind :443/health gagal), tidak sukses palsu.
//! SECURITY: sudoPassword tidak pernah di-log/dikembalikan; apiKey tidak di-log.
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::stub_mitm_manager as mgr;

fn settings_hooks(state: &crate::AppState) -> mgr::SettingsHooks {
    let db_get = state.db.clone();
    let db_update = state.db.clone();
    mgr::SettingsHooks {
        get: Box::new(move || {
            let db = db_get.clone();
            tokio::task::block_in_place(|| {
                let rt = tokio::runtime::Handle::current();
                rt.block_on(crate::db::repos::settingsRepo::get_settings(&db))
                    .unwrap_or_else(|_| json!({}))
            })
        }),
        update: Box::new(move |updates: Value| {
            let db = db_update.clone();
            tokio::task::block_in_place(|| {
                let rt = tokio::runtime::Handle::current();
                let _ = rt.block_on(crate::db::repos::settingsRepo::update_settings(
                    &db, &updates,
                ));
            });
        }),
    }
}

fn is_win() -> bool {
    cfg!(windows)
}

fn requires_sudo_password(pwd: &str, hooks: &mgr::SettingsHooks) -> bool {
    !is_win()
        && pwd.is_empty()
        && mgr::load_encrypted_password(Some(hooks)).is_none()
        && crate::stub_mitm_dns_dnsConfig::is_sudo_password_required()
}

fn check_privilege(pwd: &str, hooks: &mgr::SettingsHooks) -> bool {
    if is_win() {
        return crate::stub_mitm_winElevated::is_admin();
    }
    if crate::stub_mitm_winElevated::is_admin() {
        return true;
    }
    if !crate::stub_mitm_dns_dnsConfig::is_sudo_password_required() {
        return true;
    }
    !pwd.is_empty() || mgr::load_encrypted_password(Some(hooks)).is_some()
}

fn resolve_password(provided: Option<&str>, hooks: &mgr::SettingsHooks) -> String {
    if let Some(p) = provided.filter(|s| !s.is_empty()) {
        return p.to_string();
    }
    if let Some(p) = mgr::get_cached_password() {
        return p;
    }
    mgr::load_encrypted_password(Some(hooks)).unwrap_or_default()
}

fn normalize_router_base(input: &str) -> Result<String, String> {
    let t = input.trim().trim_end_matches('/');
    if t.is_empty() {
        return Ok(mgr::DEFAULT_MITM_ROUTER_BASE.to_string());
    }
    let u = url::Url::parse(t).map_err(|_| "Invalid MITM router URL".to_string())?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return Err("MITM router URL must use http or https".to_string());
    }
    Ok(t.to_string())
}

fn err(status: axum::http::StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

pub async fn get(State(state): State<crate::AppState>) -> Response {
    let hooks = settings_hooks(&state);
    let status = mgr::get_mitm_status().await;
    let settings = crate::db::repos::settingsRepo::get_settings(&state.db)
        .await
        .unwrap_or_else(|_| json!({}));
    let has_cached = mgr::get_cached_password().is_some()
        || mgr::load_encrypted_password(Some(&hooks)).is_some();
    let dns_status: serde_json::Map<String, Value> = status
        .dns_status
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    (axum::http::StatusCode::OK, Json(json!({
        "running": status.running,
        "pid": status.pid,
        "certExists": status.cert_exists,
        "certTrusted": status.cert_trusted,
        "dnsStatus": Value::Object(dns_status),
        "hasCachedPassword": has_cached,
        "isWin": is_win(),
        "needsSudoPassword": !is_win() && !has_cached && crate::stub_mitm_dns_dnsConfig::is_sudo_password_required(),
        "isAdmin": crate::stub_mitm_winElevated::is_admin(),
        "mitmRouterBaseUrl": settings.get("mitmRouterBaseUrl").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(mgr::DEFAULT_MITM_ROUTER_BASE),
    }))).into_response()
}

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let hooks = settings_hooks(&state);
    let api_key = body.get("apiKey").and_then(Value::as_str).unwrap_or("");
    let pwd = resolve_password(body.get("sudoPassword").and_then(Value::as_str), &hooks);
    let provided_pwd = body
        .get("sudoPassword")
        .and_then(Value::as_str)
        .unwrap_or("");
    if api_key.trim().is_empty() {
        return err(axum::http::StatusCode::BAD_REQUEST, "Missing apiKey");
    }
    if requires_sudo_password(&pwd, &hooks) {
        return err(axum::http::StatusCode::BAD_REQUEST, "Missing sudoPassword");
    }
    if !check_privilege(&pwd, &hooks) {
        return err(
            axum::http::StatusCode::FORBIDDEN,
            if is_win() {
                "Administrator required — restart 9Router as Administrator"
            } else {
                "Root or sudo password required to start MITM"
            },
        );
    }
    if let Some(raw) = body.get("mitmRouterBaseUrl").and_then(Value::as_str) {
        match normalize_router_base(raw) {
            Ok(normalized) => {
                let _ = crate::db::repos::settingsRepo::update_settings(
                    &state.db,
                    &json!({ "mitmRouterBaseUrl": normalized }),
                )
                .await;
            }
            Err(e) => return err(axum::http::StatusCode::BAD_REQUEST, &e),
        }
    }
    let force_kill = body
        .get("forceKillPort443")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    match mgr::start_server(Some(&hooks), Some(api_key), Some(&pwd), force_kill).await {
        Ok((running, pid)) => {
            if !is_win() && !provided_pwd.is_empty() {
                mgr::set_cached_password(Some(pwd));
            }
            (
                axum::http::StatusCode::OK,
                Json(json!({ "success": true, "running": running, "pid": pid })),
            )
                .into_response()
        }
        Err(e) => {
            if let Some((_, owner)) = e.split_once("[PORT_443_BUSY portOwner=") {
                let owner_json: Value =
                    serde_json::from_str(owner.trim_end_matches(']')).unwrap_or(json!({}));
                let msg = e.split(" [PORT_443_BUSY").next().unwrap_or(&e).to_string();
                return (
                    axum::http::StatusCode::CONFLICT,
                    Json(json!({ "error": msg, "code": "PORT_443_BUSY", "portOwner": owner_json })),
                )
                    .into_response();
            }
            err(axum::http::StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
    }
}

pub async fn delete(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let hooks = settings_hooks(&state);
    let pwd = resolve_password(body.get("sudoPassword").and_then(Value::as_str), &hooks);
    if requires_sudo_password(&pwd, &hooks) {
        return err(axum::http::StatusCode::BAD_REQUEST, "Missing sudoPassword");
    }
    let provided_pwd = body
        .get("sudoPassword")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    mgr::stop_server(Some(&hooks), Some(&pwd)).await;
    if !is_win() && !provided_pwd.is_empty() {
        mgr::set_cached_password(Some(provided_pwd));
    }
    (
        axum::http::StatusCode::OK,
        Json(json!({ "success": true, "running": false })),
    )
        .into_response()
}

pub async fn patch(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let hooks = settings_hooks(&state);
    let tool = body
        .get("tool")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pwd = resolve_password(body.get("sudoPassword").and_then(Value::as_str), &hooks);
    let provided_pwd = body
        .get("sudoPassword")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if tool.is_empty() && action != "trust-cert" {
        return err(
            axum::http::StatusCode::BAD_REQUEST,
            "tool and action required",
        );
    }
    if action.is_empty() {
        return err(
            axum::http::StatusCode::BAD_REQUEST,
            "tool and action required",
        );
    }
    if requires_sudo_password(&pwd, &hooks) {
        return err(axum::http::StatusCode::BAD_REQUEST, "Missing sudoPassword");
    }
    if !check_privilege(&pwd, &hooks) {
        return err(
            axum::http::StatusCode::FORBIDDEN,
            if is_win() {
                "Administrator required — restart 9Router as Administrator"
            } else {
                "Root or sudo password required to modify DNS"
            },
        );
    }
    let result = match action.as_str() {
        "enable" => mgr::enable_tool_dns(Some(&hooks), &tool, Some(&pwd))
            .await
            .map(|_| Value::Null),
        "disable" => mgr::disable_tool_dns(Some(&hooks), &tool, Some(&pwd))
            .await
            .map(|_| Value::Null),
        "trust-cert" => mgr::trust_cert(Some(&hooks), Some(&pwd))
            .await
            .map(|_| Value::Null),
        _ => {
            return err(
                axum::http::StatusCode::BAD_REQUEST,
                "action must be enable, disable, or trust-cert",
            )
        }
    };
    if let Err(e) = result {
        return err(axum::http::StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    if !is_win() && !provided_pwd.is_empty() {
        mgr::set_cached_password(Some(provided_pwd));
    }
    let status = mgr::get_mitm_status().await;
    if action == "trust-cert" {
        return (
            axum::http::StatusCode::OK,
            Json(json!({ "success": true, "certTrusted": status.cert_trusted })),
        )
            .into_response();
    }
    let dns_status: serde_json::Map<String, Value> = status
        .dns_status
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    (
        axum::http::StatusCode::OK,
        Json(json!({ "success": true, "dnsStatus": Value::Object(dns_status) })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_base_validation_mirrors_js() {
        assert_eq!(
            normalize_router_base("").unwrap(),
            mgr::DEFAULT_MITM_ROUTER_BASE
        );
        assert_eq!(
            normalize_router_base("https://example.com///").unwrap(),
            "https://example.com"
        );
        assert!(normalize_router_base("ftp://example.com").is_err());
        assert!(normalize_router_base("bukan url").is_err());
    }
}
