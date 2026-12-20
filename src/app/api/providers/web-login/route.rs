//! Port /api/providers/web-login (1:1 dari 9router).
//! POST mendaftarkan `CdpWebLoginRunner` statis (Chrome headed via CDP,
//! lihat `open-sse/services/webLogin.rs`) ke `start_web_login`. GET status
//! + persistence DB identik asal.
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

fn provider_display(id: &str) -> String {
    crate::registry::by_id(id)
        .and_then(|d| d.display_name())
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string())
}

pub async fn get(s: State<AppState>, Query(q): Query<HashMap<String, String>>) -> Response {
    let provider = q.get("provider").cloned();
    if provider.is_none() {
        let providers = crate::open_sse_services_web_login_config::list_web_login_providers();
        let profiles = crate::open_sse_services_web_login::list_web_login_profiles();
        return Json(json!({"providers": providers, "profiles": profiles})).into_response();
    }
    let provider = provider.unwrap();
    let session = crate::open_sse_services_web_login::get_web_login_status(&provider);
    let Some(session) = session else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "No login session for this provider"})),
        )
            .into_response();
    };
    // ponytail: session web-login Rust tidak menyimpan savedConnectionId/accountEmail/profile
    // terpisah di struct yang sama seperti JS (field JS dinamis). Persistence di sini
    // hanya bila credential hadir dan status success — sama seperti asal, credential
    // di-drop dari sesi setelah persist (di Rust sesi adalah clone; credential asli
    // tidak dimutasi di registry global oleh route ini).
    let mut status = session.status.clone();
    let mut error: Option<String> = session.error.clone();
    let mut connection_id: Value = Value::Null;
    let mut email_out: Value = Value::Null;
    if status == "success" {
        if let Some(credential) = session.credential.as_ref() {
            let identity = crate::open_sse_services_web_identity::fetch_web_identity_default(
                &provider, credential,
            )
            .await;
            if identity.status == "invalid" {
                status = "error".into();
                error = Some(
                    identity
                        .error
                        .unwrap_or_else(|| "The captured session was rejected".into()),
                );
                return Json(json!({"provider": provider, "status": status, "profile": session.profile, "error": error})).into_response();
            }
            let email = identity.email;
            let name = if email.is_empty() {
                provider_display(&provider)
            } else {
                email.clone()
            };
            let mut psd = json!({"authMethod": "web-login"});
            if let Some(cfg) =
                crate::open_sse_services_web_login_config::get_web_login_config(&provider)
            {
                if matches!(
                    cfg.credential_from,
                    crate::open_sse_services_web_login_config::CredentialFrom::LocalStorageValue
                ) {
                    psd["tokenSource"] = json!("localStorage");
                }
            }
            let rows = crate::db::repos::connectionsRepo::get_provider_connections(
                &s.db,
                &json!({"provider": provider}),
            )
            .await
            .unwrap_or_default();
            let mut web_rows: Vec<Value> = rows
                .into_iter()
                .filter(|c| {
                    c.get("providerSpecificData")
                        .and_then(|p| p.get("authMethod"))
                        .and_then(Value::as_str)
                        == Some("web-login")
                })
                .collect();
            web_rows.sort_by(|a, b| {
                let ta = a.get("updatedAt").and_then(Value::as_str).unwrap_or("");
                let tb = b.get("updatedAt").and_then(Value::as_str).unwrap_or("");
                tb.cmp(ta)
            });
            let existing = if !email.is_empty() {
                web_rows
                    .iter()
                    .find(|c| c.get("email").and_then(Value::as_str) == Some(email.as_str()))
                    .cloned()
            } else if web_rows.len() == 1 {
                Some(web_rows[0].clone())
            } else {
                None
            };
            let save = async {
                if let Some(existing) = &existing {
                    let eid = existing
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let mut psd_merged = existing
                        .get("providerSpecificData")
                        .cloned()
                        .unwrap_or(json!({}));
                    if let (Some(m), Some(p)) = (psd_merged.as_object_mut(), psd.as_object()) {
                        for (k, v) in p {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                    let email_val = if email.is_empty() {
                        existing.get("email").cloned().unwrap_or(Value::Null)
                    } else {
                        json!(email)
                    };
                    let data = json!({"apiKey": credential, "name": name, "email": email_val, "providerSpecificData": psd_merged, "testStatus": "active", "lastError": Value::Null, "lastErrorAt": Value::Null, "isActive": true});
                    let updated = crate::db::repos::connectionsRepo::update_provider_connection(
                        &s.db, &eid, &data,
                    )
                    .await
                    .ok()
                    .flatten();
                    let cid = updated
                        .as_ref()
                        .and_then(|u| u.get("id"))
                        .cloned()
                        .unwrap_or_else(|| json!(eid));
                    for dup in &web_rows {
                        if dup.get("id") == existing.get("id") {
                            continue;
                        }
                        if dup.get("email").and_then(Value::as_str) == Some(email.as_str())
                            && !email.is_empty()
                        {
                            let _ = crate::db::repos::connectionsRepo::delete_provider_connection(
                                &s.db,
                                dup.get("id").and_then(Value::as_str).unwrap_or(""),
                            )
                            .await;
                        }
                    }
                    cid
                } else {
                    let data = json!({"provider": provider, "authType": "cookie", "name": name, "email": if email.is_empty() { Value::Null } else { json!(email) }, "apiKey": credential, "priority": 1, "providerSpecificData": psd, "isActive": true, "testStatus": "active", "allowOverwrite": false});
                    match crate::db::repos::connectionsRepo::create_provider_connection(
                        &s.db, &data,
                    )
                    .await
                    {
                        Ok(c) => c.get("id").cloned().unwrap_or(Value::Null),
                        Err(e) => {
                            if let Some(conf) = e.downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>() {
                                return json!({"__error": format!("A connection named \"{}\" already exists — edit or delete it first", conf.existing_name.clone().unwrap_or_default())});
                            }
                            return json!({"__error": "Failed to save connection"});
                        }
                    }
                }
            };
            let saved = save.await;
            if let Some(msg) = saved.get("__error").and_then(Value::as_str) {
                status = "error".into();
                error = Some(msg.to_string());
                return Json(json!({"provider": provider, "status": status, "profile": session.profile, "error": error})).into_response();
            }
            connection_id = saved;
            email_out = if email.is_empty() {
                Value::Null
            } else {
                json!(email)
            };
        }
    }
    let preview = session
        .credential
        .as_ref()
        .map(|c| format!("{}…", &c.chars().take(10).collect::<String>()));
    Json(json!({
        "provider": provider,
        "status": status,
        "profile": session.profile,
        "error": error,
        "connectionId": connection_id,
        "email": email_out,
        "credentialPreview": preview,
    }))
    .into_response()
}

static CDP_WEB_LOGIN_RUNNER: crate::open_sse_services_web_login::CdpWebLoginRunner =
    crate::open_sse_services_web_login::CdpWebLoginRunner;

pub async fn post(Json(b): Json<Value>) -> Response {
    let provider = b
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let profile = b
        .get("profile")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let profile = if profile.is_empty() {
        "default".to_string()
    } else {
        profile
    };
    if crate::open_sse_services_web_login_config::get_web_login_config(&provider).is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("Web login not supported for \"{provider}\"")})),
        )
            .into_response();
    }
    match crate::open_sse_services_web_login::start_web_login(
        &provider,
        Some(&profile),
        &CDP_WEB_LOGIN_RUNNER,
    ) {
        Ok(session) => (
            StatusCode::ACCEPTED,
            Json(
                json!({"provider": provider, "profile": session.profile, "status": session.status}),
            ),
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response(),
    }
}

pub async fn delete(Query(q): Query<HashMap<String, String>>) -> Response {
    let provider = q.get("provider").cloned().unwrap_or_default();
    if provider.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "provider is required"})),
        )
            .into_response();
    }
    Json(json!({"cancelled": crate::open_sse_services_web_login::cancel_web_login(&provider)}))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web_login_display_fallback() {
        assert_eq!(provider_display("unknown-xyz"), "unknown-xyz");
    }
}
