//! Port dari 9router `src/app/api/usage/[connectionId]/codex-reset-credits/route.js`
//! (`GET/POST /api/usage/{connectionId}/codex-reset-credits`).

use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use super::super::route::{build_proxy_options, refresh_and_update_credentials};

const AUTH_EXPIRED_PATTERNS: &[&str] = &[
    "expired",
    "authentication",
    "unauthorized",
    "401",
    "re-authorize",
];

fn is_auth_expired_value(value: Option<&Value>) -> bool {
    let Some(v) = value else { return false };
    let text = match v {
        Value::String(s) => s.to_lowercase(),
        other => other.to_string().to_lowercase(),
    };
    AUTH_EXPIRED_PATTERNS.iter().any(|p| text.contains(p))
}

fn is_auth_expired_result(result: &Value) -> bool {
    is_auth_expired_value(result.get("message"))
        || is_auth_expired_value(result.get("code"))
        || is_auth_expired_value(result.get("raw").and_then(|r| r.get("detail")))
        || is_auth_expired_value(result.get("raw").and_then(|r| r.get("error")))
}

fn is_auth_expired_error(message: &str) -> bool {
    is_auth_expired_value(Some(&Value::String(message.to_string())))
}

fn get_response_for_consume_result(result: &Value, redeem_request_id: &str) -> Response {
    if result.get("ok").and_then(Value::as_bool) == Some(true) {
        return Json(json!({
            "code": result.get("code").cloned().unwrap_or(Value::Null),
            "reset": true,
            "windows_reset": result.get("windowsReset").cloned().unwrap_or(Value::Null),
            "redeemRequestId": redeem_request_id,
            "credit": result.get("raw").and_then(|r| r.get("credit")).cloned().unwrap_or(Value::Null),
        }))
        .into_response();
    }

    if result.get("noCredit").and_then(Value::as_bool) == Some(true) {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "code": "no_credit",
                "reset": false,
                "windows_reset": result.get("windowsReset").cloned().unwrap_or(Value::Null),
                "message": "No Codex reset credits available.",
            })),
        )
            .into_response();
    }

    let status = result.get("status").and_then(Value::as_i64).unwrap_or(0);
    let out_status = if (400..500).contains(&status) {
        StatusCode::from_u16(status as u16).unwrap_or(StatusCode::BAD_GATEWAY)
    } else {
        StatusCode::BAD_GATEWAY
    };
    (
        out_status,
        Json(json!({
            "code": result.get("code").cloned().unwrap_or_else(|| json!("unknown_response")),
            "reset": false,
            "windows_reset": result.get("windowsReset").cloned().unwrap_or(Value::Null),
            "message": result.get("message").and_then(Value::as_str)
                .unwrap_or("Codex reset credit consume returned an unexpected response."),
        })),
    )
        .into_response()
}

async fn clear_local_rate_limit_locks(db: &crate::db::driver::DbPool, connection: &Value) {
    let mut update =
        crate::open_sse_services_account_fallback::build_clear_model_locks_update(connection);
    update.insert("testStatus".into(), json!("active"));
    let conn_id = connection.get("id").and_then(Value::as_str).unwrap_or("");
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(
        db,
        conn_id,
        &Value::Object(update),
    )
    .await;
}

struct Resolved {
    connection: Value,
    is_oauth: bool,
    proxy_options: Value,
}

async fn get_codex_connection(
    db: &crate::db::driver::DbPool,
    connection_id: &str,
) -> Result<Resolved, Response> {
    let connection =
        match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, connection_id)
            .await
        {
            Ok(Some(c)) => c,
            _ => {
                return Err((
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Connection not found" })),
                )
                    .into_response());
            }
        };

    if connection.get("provider").and_then(Value::as_str) != Some("codex") {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "error": "Codex reset credits are only available for Codex connections." }),
            ),
        )
            .into_response());
    }

    let auth_type = connection
        .get("authType")
        .and_then(Value::as_str)
        .unwrap_or("");
    let is_oauth = auth_type == "oauth";
    let is_access_token = auth_type == "access_token";
    if !is_oauth && !is_access_token {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Codex reset credits require an OAuth or access-token connection." })),
        )
            .into_response());
    }

    let proxy_options = build_proxy_options(db, &connection).await;
    Ok(Resolved {
        connection,
        is_oauth,
        proxy_options,
    })
}

async fn refresh_codex_connection(
    db: &crate::db::driver::DbPool,
    connection: Value,
    proxy_options: &Value,
) -> Result<Value, Response> {
    match refresh_and_update_credentials(db, connection, false, proxy_options).await {
        Ok(result) => Ok(result.get("connection").cloned().unwrap_or(Value::Null)),
        Err(e) => Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": format!("Credential refresh failed: {e}") })),
        )
            .into_response()),
    }
}

/// `GET /api/usage/{connectionId}/codex-reset-credits`
pub async fn get(
    State(state): State<crate::AppState>,
    AxumPath(connection_id): AxumPath<String>,
) -> Response {
    let mut connection: Option<Value> = None;
    let resolved = match get_codex_connection(&state.db, &connection_id).await {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    connection = Some(resolved.connection.clone());
    let mut conn = resolved.connection;
    let is_oauth = resolved.is_oauth;
    let proxy_options = resolved.proxy_options;

    if is_oauth {
        match refresh_codex_connection(&state.db, conn.clone(), &proxy_options).await {
            Ok(c) => {
                conn = c;
                connection = Some(conn.clone());
            }
            Err(resp) => return resp,
        }
    }

    let proxy_ref =
        crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(&proxy_options));
    let access_token = conn
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    let psd = conn.get("providerSpecificData").cloned();
    let result = match crate::open_sse_services_usage::get_codex_rate_limit_reset_credits(
        access_token.as_deref(),
        Some(&proxy_ref),
        psd.as_ref(),
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            if !is_oauth
                || conn
                    .get("refreshToken")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s.is_empty())
                || !is_auth_expired_error(&e)
            {
                let provider = connection
                    .as_ref()
                    .and_then(|c| c.get("provider"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                tracing::warn!("[Codex Reset Credits] {provider}: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e })),
                )
                    .into_response();
            }
            match refresh_and_update_credentials(&state.db, conn.clone(), true, &proxy_options)
                .await
            {
                Ok(retry) => {
                    conn = retry.get("connection").cloned().unwrap_or(conn);
                    let at = conn
                        .get("accessToken")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let psd2 = conn.get("providerSpecificData").cloned();
                    match crate::open_sse_services_usage::get_codex_rate_limit_reset_credits(
                        at.as_deref(),
                        Some(&proxy_ref),
                        psd2.as_ref(),
                    )
                    .await
                    {
                        Ok(v) => v,
                        Err(e2) => {
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({ "error": e2 })),
                            )
                                .into_response();
                        }
                    }
                }
                Err(e2) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e2 })),
                    )
                        .into_response();
                }
            }
        }
    };

    Json(result).into_response()
}

/// `POST /api/usage/{connectionId}/codex-reset-credits`
pub async fn post(
    State(state): State<crate::AppState>,
    AxumPath(connection_id): AxumPath<String>,
) -> Response {
    let resolved = match get_codex_connection(&state.db, &connection_id).await {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut conn = resolved.connection;
    let is_oauth = resolved.is_oauth;
    let proxy_options = resolved.proxy_options;

    if is_oauth {
        match refresh_codex_connection(&state.db, conn.clone(), &proxy_options).await {
            Ok(c) => conn = c,
            Err(resp) => return resp,
        }
    }

    // Server-generated redeem id prevents client-controlled replay.
    let redeem_request_id = uuid::Uuid::new_v4().to_string();
    let proxy_ref =
        crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(&proxy_options));

    let access_token = conn
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut consume_result =
        match crate::open_sse_services_usage::consume_codex_rate_limit_reset_credit(
            access_token.as_deref(),
            Some(&redeem_request_id),
            Some(&proxy_ref),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                let provider = conn
                    .get("provider")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                tracing::warn!("[Codex Reset Credits] {provider}: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e })),
                )
                    .into_response();
            }
        };

    if is_oauth
        && is_auth_expired_result(&consume_result)
        && conn
            .get("refreshToken")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    {
        match refresh_and_update_credentials(&state.db, conn.clone(), true, &proxy_options).await {
            Ok(retry) => {
                conn = retry.get("connection").cloned().unwrap_or(conn);
                let at = conn
                    .get("accessToken")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Ok(v) =
                    crate::open_sse_services_usage::consume_codex_rate_limit_reset_credit(
                        at.as_deref(),
                        Some(&redeem_request_id),
                        Some(&proxy_ref),
                    )
                    .await
                {
                    consume_result = v;
                }
            }
            Err(e) => {
                let provider = conn
                    .get("provider")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                tracing::warn!("[Codex Reset Credits] {provider}: force refresh failed: {e}");
            }
        }
    }

    if consume_result.get("ok").and_then(Value::as_bool) == Some(true) {
        clear_local_rate_limit_locks(&state.db, &conn).await;
    }

    get_response_for_consume_result(&consume_result, &redeem_request_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_expired_detection_matches_js() {
        assert!(is_auth_expired_result(
            &json!({ "message": "authentication failed" })
        ));
        assert!(is_auth_expired_result(
            &json!({ "raw": { "detail": "401" } })
        ));
        assert!(!is_auth_expired_result(&json!({ "message": "all good" })));
    }
}
