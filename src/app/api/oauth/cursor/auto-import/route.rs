//! Port GET /api/oauth/cursor/auto-import (1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}
fn iso_plus_ms(ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        + ms;
    format!("{now}")
}

const ACCESS_TOKEN_KEYS: &[&str] = &["cursorAuth/accessToken", "cursorAuth/token"];
const REFRESH_TOKEN_KEY: &str = "cursorAuth/refreshToken";
const DPOP_KEY: &str = "cursorAuth/dpopKey";
const MACHINE_ID_KEYS: &[&str] = &[
    "storage.serviceMachineId",
    "storage.machineId",
    "telemetry.machineId",
];

fn candidate_paths() -> Vec<std::path::PathBuf> {
    let home = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        let base = home.join("Library").join("Application Support");
        return vec![
            base.join("Cursor/User/globalStorage/state.vscdb"),
            base.join("Cursor - Insiders/User/globalStorage/state.vscdb"),
        ];
    }
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home.join("AppData").join("Roaming"));
        let local = std::env::var("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home.join("AppData").join("Local"));
        return vec![
            appdata.join("Cursor/User/globalStorage/state.vscdb"),
            appdata.join("Cursor - Insiders/User/globalStorage/state.vscdb"),
            local.join("Cursor/User/globalStorage/state.vscdb"),
            local.join("Programs/Cursor/User/globalStorage/state.vscdb"),
        ];
    }
    vec![
        home.join(".config/Cursor/User/globalStorage/state.vscdb"),
        home.join(".config/cursor/User/globalStorage/state.vscdb"),
    ]
}

fn normalize_str(v: &str) -> String {
    let t = v.trim();
    if let Ok(parsed) = serde_json::from_str::<Value>(t) {
        if let Some(s) = parsed.as_str() {
            return s.to_string();
        }
    }
    t.to_string()
}

#[derive(Debug, Default)]
struct Extracted {
    access_token: Option<String>,
    refresh_token: Option<String>,
    dpop_key: Option<String>,
    machine_id: Option<String>,
}

async fn extract_via_cli(db_path: &std::path::Path) -> Result<Extracted, String> {
    let query = |sql: String| {
        let db = db_path.to_path_buf();
        async move {
            let out = tokio::process::Command::new("sqlite3")
                .arg(&db)
                .arg(&sql)
                .output()
                .await
                .map_err(|e| e.to_string())?;
            Ok::<String, String>(String::from_utf8_lossy(&out.stdout).into_owned())
        }
    };
    let mut ex = Extracted::default();
    for key in ACCESS_TOKEN_KEYS {
        if let Ok(raw) = query(format!(
            "SELECT value FROM itemTable WHERE key='{key}' LIMIT 1"
        ))
        .await
        {
            if !raw.trim().is_empty() {
                ex.access_token = Some(normalize_str(&raw));
                break;
            }
        }
    }
    for key in MACHINE_ID_KEYS {
        if let Ok(raw) = query(format!(
            "SELECT value FROM itemTable WHERE key='{key}' LIMIT 1"
        ))
        .await
        {
            if !raw.trim().is_empty() {
                ex.machine_id = Some(normalize_str(&raw));
                break;
            }
        }
    }
    if let Ok(raw) = query(format!(
        "SELECT value FROM itemTable WHERE key='{REFRESH_TOKEN_KEY}' LIMIT 1"
    ))
    .await
    {
        let n = normalize_str(&raw);
        if !n.is_empty() {
            ex.refresh_token = Some(n);
        }
    }
    if let Ok(raw) = query(format!(
        "SELECT value FROM itemTable WHERE key='{DPOP_KEY}' LIMIT 1"
    ))
    .await
    {
        let t = raw.trim().to_string();
        if !t.is_empty() {
            ex.dpop_key = Some(t);
        }
    }
    Ok(ex)
}

async fn reveal(
    ex: Extracted,
) -> Result<
    (
        Option<String>,
        Option<String>,
        Option<Value>,
        Option<String>,
    ),
    String,
> {
    let encrypted = crate::open_sse_utils_cursor_session::is_encrypted_cursor_secret(
        ex.access_token.as_deref(),
    ) || crate::open_sse_utils_cursor_session::is_encrypted_cursor_secret(
        ex.refresh_token.as_deref(),
    );
    if !encrypted {
        let dpop = ex
            .dpop_key
            .as_ref()
            .and_then(|k| {
                crate::open_sse_utils_cursor_session::decode_stored_dpop_key(Some(&json!(k)), None)
                    .ok()
            })
            .flatten();
        return Ok((ex.access_token, ex.refresh_token, dpop, ex.machine_id));
    }
    if !cfg!(target_os = "macos") {
        return Err("This Cursor login is encrypted at rest. Decrypt it on the Mac that holds the Cursor Safe Storage keychain item.".into());
    }
    // ponytail: keychain `security find-generic-password` hanya macOS — di Linux
    // jalur terenkripsi gagal eksplisit di atas (sama seperti asal non-darwin).
    let out = tokio::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Cursor Safe Storage",
            "-a",
            "Cursor",
            "-w",
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let password = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if password.is_empty() {
        return Err("Cursor Safe Storage keychain item is empty".into());
    }
    let session = json!({"accessToken": ex.access_token, "refreshToken": ex.refresh_token, "machineId": ex.machine_id, "dpopKey": ex.dpop_key});
    let unwrapped = crate::open_sse_utils_cursor_session::unwrap_cursor_stored_session(
        &session,
        Some(&password),
    )?;
    Ok((
        unwrapped.access_token,
        unwrapped.refresh_token,
        unwrapped.dpop_jwk,
        unwrapped
            .machine_id
            .and_then(|v| v.as_str().map(str::to_string)),
    ))
}

pub async fn get() -> Response {
    let candidates = candidate_paths();
    let mut db_path: Option<std::path::PathBuf> = None;
    for c in &candidates {
        if c.exists() {
            db_path = Some(c.clone());
            break;
        }
    }
    let Some(db_path) = db_path else {
        let checked: Vec<String> = candidates.iter().map(|p| p.display().to_string()).collect();
        return Json(json!({"found": false, "error": format!("Cursor database not found. Checked locations:\n{}\n\nMake sure Cursor IDE is installed and opened at least once.", checked.join("\n"))})).into_response();
    };
    if cfg!(target_os = "linux") {
        let which = tokio::process::Command::new("which")
            .arg("cursor")
            .output()
            .await;
        let installed = which.map(|o| o.status.success()).unwrap_or(false)
            || std::path::Path::new(&format!(
                "{}/.local/share/applications/cursor.desktop",
                std::env::var("HOME").unwrap_or_default()
            ))
            .exists();
        if !installed {
            return Json(json!({"found": false, "error": "Cursor config files found but Cursor IDE does not appear to be installed. Skipping auto-import."})).into_response();
        }
    }
    // ponytail: strategi better-sqlite3 (native) tidak tersedia di Rust — memakai
    // sqlite3 CLI (strategi 2 asal). Bila CLI absen, jatuh ke manual seperti asal.
    let extracted = match extract_via_cli(&db_path).await {
        Ok(e) => e,
        Err(_) => Extracted::default(),
    };
    if extracted.access_token.is_some() && extracted.machine_id.is_some() {
        match reveal(extracted).await {
            Ok((access, refresh, dpop, machine)) => {
                let mut payload =
                    json!({"found": true, "accessToken": access, "machineId": machine});
                if let Some(r) = refresh {
                    payload["refreshToken"] = json!(r);
                }
                if let Some(d) = dpop {
                    payload["dpopJwk"] = d;
                }
                return Json(payload).into_response();
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"found": false, "error": e})),
                )
                    .into_response()
            }
        }
    }
    Json(json!({"found": false, "windowsManual": true, "dbPath": db_path.display().to_string()}))
        .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_json_string() {
        assert_eq!(normalize_str("\"abc\""), "abc");
        assert_eq!(normalize_str("abc"), "abc");
    }
}
