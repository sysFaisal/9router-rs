//! Port claude-settings (JSON file IO penuh).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn settings_path() -> std::path::PathBuf {
    jpath(&[".claude", "settings.json"])
}
fn json_path() -> std::path::PathBuf {
    jpath(&[".claude.json"])
}
async fn installed() -> bool {
    installed_cmd("claude", &settings_path()).await
}
async fn installed_cmd(c: &str, m: &std::path::Path) -> bool {
    which(c, npm_path_env()).await || exists(m)
}
fn read_claude_json() -> Option<Value> {
    let s = std::fs::read_to_string(json_path()).ok()?;
    serde_json::from_str(&strip_trailing_commas(&s)).ok()
}
fn write_mcp(mcp: Option<Value>) -> Result<(), String> {
    let p = json_path();
    let mut data = read_json(&p).unwrap_or(json!({}));
    let mut m = data.as_object().cloned().unwrap_or_default();
    if let Some(mcp) = mcp {
        if mcp.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            let mut cur = m
                .get("mcpServers")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (k, v) in mcp.as_object().cloned().unwrap_or_default() {
                cur.insert(k, v);
            }
            m.insert("mcpServers".into(), Value::Object(cur));
        }
    } else if let Some(s) = m.get_mut("mcpServers").and_then(Value::as_object_mut) {
        s.remove("exa");
        if s.is_empty() {
            m.remove("mcpServers");
        }
    }
    write_json(&p, &Value::Object(m))
}
pub async fn get(_s: State<AppState>) -> Response {
    if !installed().await {
        return Json(
            json!({"installed":false,"settings":null,"message":"Claude CLI is not installed"}),
        )
        .into_response();
    }
    let settings = read_json(&settings_path());
    let has = settings
        .as_ref()
        .and_then(|v| v.get("env"))
        .and_then(|e| e.get("ANTHROPIC_BASE_URL"))
        .is_some();
    let cj = read_claude_json();
    Json(json!({"installed":true,"settings":settings,"has9Router":has,"exaMcpEnabled":cj.as_ref().and_then(|v|v.get("mcpServers")).and_then(|m|m.get("exa")).is_some(),"settingsPath":settings_path().to_string_lossy()})).into_response()
}
pub async fn post(_s: State<AppState>, Json(body): Json<Value>) -> Response {
    let Some(env) = body.get("env").filter(|v| v.is_object()) else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid env object"})),
        )
            .into_response();
    };
    let p = settings_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut cur = if p.exists() {
        match read_json_strict(&p) {
            Ok(v) => v,
            Err(e) => {
                return (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error":"Failed to update claude settings"})),
                )
                    .into_response()
            }
        }
    } else {
        json!({})
    };
    let mut envm = obj(env);
    if let Some(u) = envm
        .get("ANTHROPIC_BASE_URL")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
    {
        if !u.ends_with("/v1") {
            envm.insert("ANTHROPIC_BASE_URL".into(), json!(format!("{u}/v1")));
        }
    }
    if cur
        .get("env")
        .and_then(|e| e.get("ANTHROPIC_AUTH_TOKEN"))
        .is_some()
    {
        envm.remove("ANTHROPIC_AUTH_TOKEN");
    }
    let mut newm = obj(&cur);
    let mut curenv = cur
        .get("env")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (k, v) in envm {
        curenv.insert(k, v);
    }
    if truthy(&body, "autoCompactWindow") {
        let v = body.get("autoCompactWindow").unwrap().to_string();
        curenv.insert(
            "CLAUDE_CODE_AUTO_COMPACT_WINDOW".into(),
            json!(v.trim_matches('"')),
        );
    } else {
        curenv.remove("CLAUDE_CODE_AUTO_COMPACT_WINDOW");
    }
    newm.insert("hasCompletedOnboarding".into(), json!(true));
    newm.insert("env".into(), Value::Object(curenv));
    if let Err(_) = write_json(&p, &Value::Object(newm.clone())) {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update claude settings"})),
        )
            .into_response();
    }
    let _ = write_mcp(if truthy(&body, "exaMcpEnabled") {
        Some(json!({"exa":{"type":"http","url":"https://mcp.exa.ai/mcp"}}))
    } else {
        None
    });
    Json(json!({"success":true,"message":"Settings updated successfully"})).into_response()
}
const RESET: &[&str] = &[
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "API_TIMEOUT_MS",
    "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
];
pub async fn delete(_s: State<AppState>) -> Response {
    let p = settings_path();
    if !p.exists() {
        return Json(json!({"success":true,"message":"No settings file to reset"})).into_response();
    }
    let mut cur = match read_json_strict(&p) {
        Ok(v) => v,
        Err(_) => {
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"Failed to reset claude settings"})),
            )
                .into_response()
        }
    };
    if let Some(e) = cur.get_mut("env").and_then(Value::as_object_mut) {
        for k in RESET {
            e.remove(*k);
        }
        if e.is_empty() {
            cur.as_object_mut().unwrap().remove("env");
        }
    }
    let _ = write_mcp(None);
    let _ = write_json(&p, &cur);
    Json(json!({"success":true,"message":"Settings reset successfully"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_claude_paths() {
        assert!(settings_path().ends_with(".claude/settings.json"));
    }
}
