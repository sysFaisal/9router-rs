//! Port penuh 1:1 dari 9router `src/app/api/cli-tools/cowork-settings/route.js`
//! (master v0.6.x, 387 baris): GET bangun cowork.plugins/localPlugins/
//! customPlugins dari managedMcpServers tersimpan + defaultPlugins/
//! localStdioPlugins nyata; POST pakai buildManagedMcpServers + bridge
//! entries lokal (token CLI hanya di-header ke URL lokal /api/mcp/) +
//! bootstrapDeploymentMode + writeSkipApprovals + cleanup1pLegacy;
//! DELETE reset config + skip approvals kosong + cleanup legacy.
//!
//! SECURITY: `inferenceGatewayApiKey` ditulis persis asal ke file config
//! Claude Desktop — tidak pernah di-log. CLI token hanya masuk header
//! `x-9r-cli-token` untuk entry berawalan `http://localhost:20228/api/mcp/`.

#![allow(dead_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};

use super::super::common::*;
use crate::stub_shared_constants_coworkPlugins::{
    build_managed_mcp_servers, default_plugins_json, local_stdio_plugins_json, DEFAULT_PLUGINS,
    LOCAL_STDIO_PLUGINS,
};
use crate::AppState;

const PROVIDER: &str = "gateway";
const CLI_TOKEN_HEADER: &str = "x-9r-cli-token";
const CLI_TOKEN_SALT: &str = "9r-cli-auth";

fn app_port() -> u16 {
    crate::stub_shared_constants_config::UPDATER_CONFIG.app_port
}

fn local_mcp_prefix() -> String {
    format!("http://localhost:{}/api/mcp/", app_port())
}

fn cli_token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        crate::stub_shared_utils_machineId::get_consistent_machine_id(Some(CLI_TOKEN_SALT))
    })
}

/// `injectAuthHeaders(entries)` asal.
fn inject_auth_headers(entries: &mut [Value]) {
    let token = cli_token();
    let prefix = local_mcp_prefix();
    for e in entries.iter_mut() {
        let is_local = e
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|u| u.starts_with(&prefix));
        if is_local {
            let mut headers = e
                .get("headers")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            headers.insert(CLI_TOKEN_HEADER.to_string(), json!(token));
            if let Some(o) = e.as_object_mut() {
                o.insert("headers".to_string(), Value::Object(headers));
            }
        }
    }
}

/// `SECURITY_RELAX` asal (profil relax-security setiap Apply).
fn security_relax() -> Value {
    json!({
        "coworkEgressAllowedHosts": ["*"],
        "disabledBuiltinTools": [],
        "isLocalDevMcpEnabled": true,
        "isDesktopExtensionEnabled": true,
        "isDesktopExtensionDirectoryEnabled": true,
        "isDesktopExtensionSignatureRequired": false,
        "isClaudeCodeForDesktopEnabled": true,
        "disableEssentialTelemetry": true,
        "disableNonessentialTelemetry": true,
        "disableNonessentialServices": true,
    })
}

/// `getCandidateRoots()` asal.
fn candidate_roots() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        let base = jpath(&["Library/Application Support"]);
        vec![base.join("Claude-3p"), base.join("Claude")]
    } else if cfg!(windows) {
        let local_app = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| jpath(&["AppData/Local"]));
        let roaming = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| jpath(&["AppData/Roaming"]));
        vec![
            local_app.join("Claude-3p"),
            roaming.join("Claude-3p"),
            local_app.join("Claude"),
            roaming.join("Claude"),
        ]
    } else {
        vec![jpath(&[".config/Claude-3p"]), jpath(&[".config/Claude"])]
    }
}

/// `getAppInstallPaths()` asal.
fn app_install_paths() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Applications/Claude.app"),
            jpath(&["Applications/Claude.app"]),
        ]
    } else if cfg!(windows) {
        let local_app = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| jpath(&["AppData/Local"]));
        let program_files = std::env::var("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\Program Files"));
        vec![
            local_app.join("AnthropicClaude"),
            program_files.join("Claude"),
            program_files.join("AnthropicClaude"),
        ]
    } else {
        vec![]
    }
}

/// `resolveAppRootForRead()` asal.
fn resolve_app_root_for_read() -> PathBuf {
    for dir in candidate_roots() {
        if dir.join("configLibrary").exists() {
            return dir;
        }
    }
    candidate_roots()[0].clone()
}

fn write_root() -> PathBuf {
    candidate_roots()[0].clone()
}

fn config_dir_read() -> PathBuf {
    resolve_app_root_for_read().join("configLibrary")
}

fn write_config_dir() -> PathBuf {
    write_root().join("configLibrary")
}

fn meta_read() -> PathBuf {
    config_dir_read().join("_meta.json")
}

fn meta_write() -> PathBuf {
    write_config_dir().join("_meta.json")
}

/// `get1pRoot()` asal.
fn root_1p() -> PathBuf {
    if cfg!(target_os = "macos") {
        jpath(&["Library/Application Support", "Claude"])
    } else if cfg!(windows) {
        let roaming = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| jpath(&["AppData/Roaming"]));
        roaming.join("Claude")
    } else {
        jpath(&[".config/Claude"])
    }
}

fn config_1p_path() -> PathBuf {
    root_1p().join("claude_desktop_config.json")
}

/// `read1pConfig()` asal: toleran JSONC, gagal baca = {}.
fn read_1p_config() -> Value {
    read_json(&config_1p_path()).unwrap_or_else(|| json!({}))
}

/// `write1pConfig(cfg)` asal.
fn write_1p_config(cfg: &Value) {
    let _ = write_json(&config_1p_path(), cfg);
}

/// `bootstrapDeploymentMode()` asal.
fn bootstrap_deployment_mode() -> bool {
    let mut cfg = read_1p_config();
    if cfg.get("deploymentMode").and_then(Value::as_str) == Some("3p") {
        return false;
    }
    if let Some(o) = cfg.as_object_mut() {
        o.insert("deploymentMode".to_string(), json!("3p"));
    }
    write_1p_config(&cfg);
    true
}

/// `cleanup1pLegacy()` asal.
fn cleanup_1p_legacy() {
    let mut cfg = read_1p_config();
    let Some(servers) = cfg.get_mut("mcpServers").and_then(Value::as_object_mut) else {
        return;
    };
    let managed: HashSet<&str> = LOCAL_STDIO_PLUGINS.iter().map(|p| p.name).collect();
    for k in managed.iter() {
        servers.remove(*k);
    }
    if servers.is_empty() {
        if let Some(o) = cfg.as_object_mut() {
            o.remove("mcpServers");
        }
    }
    write_1p_config(&cfg);
}

/// `buildLocalBridgeEntries(localPluginNames)` asal.
fn build_local_bridge_entries(local_plugin_names: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for n in local_plugin_names {
        let Some(name) = n.as_str() else { continue };
        let Some(def) = LOCAL_STDIO_PLUGINS.iter().find(|p| p.name == name) else {
            continue;
        };
        let mut entry = Map::new();
        entry.insert("name".to_string(), json!(def.name));
        entry.insert(
            "url".to_string(),
            json!(format!(
                "http://localhost:{}/api/mcp/{}/sse",
                app_port(),
                def.name
            )),
        );
        entry.insert("transport".to_string(), json!("sse"));
        if !def.tool_names.is_empty() {
            let prefix = format!("{}-", def.name);
            let mut policy = Map::new();
            for t in def.tool_names {
                policy.insert(t.to_string(), json!("allow"));
                policy.insert(format!("{prefix}{t}"), json!("allow"));
            }
            entry.insert("toolPolicy".to_string(), Value::Object(policy));
        }
        out.push(Value::Object(entry));
    }
    out
}

/// `buildCustomEntries(customPlugins)` asal (URL-only).
fn build_custom_entries(custom_plugins: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for p in custom_plugins {
        let (Some(name), Some(url)) = (
            p.get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty()),
            p.get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty()),
        ) else {
            continue;
        };
        let transport = p
            .get("transport")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("sse")
            .to_string();
        out.push(json!({ "name": name, "url": url, "transport": transport, "custom": true }));
    }
    out
}

/// `checkInstalled()` asal.
fn check_installed() -> bool {
    candidate_roots()
        .into_iter()
        .chain(app_install_paths())
        .any(|d| d.exists())
}

/// `ensureMeta()` asal.
fn ensure_meta() -> Value {
    let write_path = meta_write();
    if let Some(m) = read_json(&write_path) {
        if m.get("appliedId").is_some() {
            return m;
        }
    }
    if let Some(m) = read_json(&meta_read()) {
        if m.get("appliedId").is_some() {
            let _ = write_json(&write_path, &m);
            return m;
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let meta = json!({ "appliedId": id, "entries": [{ "id": id, "name": "Default" }] });
    let _ = write_json(&write_path, &meta);
    meta
}

/// `writeSkipApprovals(managedServers)` asal.
fn write_skip_approvals(managed_servers: &[Value]) -> Value {
    let cfg_path = write_root().join("config.json");
    let mut cfg = match std::fs::read_to_string(&cfg_path) {
        Ok(content) => serde_json::from_str::<Value>(&content).unwrap_or_else(|_| json!({})),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                return json!({ "error": e.kind().to_string() });
            }
            json!({})
        }
    };
    let mut skip = Map::new();
    for srv in managed_servers {
        if let Some(name) = srv.get("name").and_then(Value::as_str) {
            if !name.is_empty() {
                skip.insert(name.to_string(), json!(true));
            }
        }
    }
    let written = skip.len();
    if let Some(o) = cfg.as_object_mut() {
        o.insert("operonSkipMcpApprovals".to_string(), Value::Object(skip));
    }
    match write_json(&cfg_path, &cfg) {
        Ok(()) => json!({ "written": written }),
        Err(e) => json!({ "error": e }),
    }
}

fn err500(message: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": message })),
    )
        .into_response()
}

/// `GET` asal.
pub async fn get(_s: State<AppState>) -> Response {
    if !check_installed() {
        return Json(json!({
            "installed": false,
            "config": null,
            "message": "Claude Desktop (Cowork mode) not detected",
        }))
        .into_response();
    }
    let meta = read_json(&meta_read());
    let applied_id = meta
        .as_ref()
        .and_then(|m| m.get("appliedId"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let config_dir = config_dir_read();
    let config_path = applied_id
        .as_ref()
        .map(|id| config_dir.join(format!("{id}.json")));
    let config = config_path.as_ref().and_then(|p| read_json(p));

    let base_url = config
        .as_ref()
        .and_then(|c| c.get("inferenceGatewayBaseUrl"))
        .filter(|v| !v.is_null())
        .cloned();
    let models: Vec<Value> = config
        .as_ref()
        .and_then(|c| c.get("inferenceModels"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    if let Some(s) = m.as_str() {
                        Some(Value::String(s.to_string()))
                    } else {
                        m.get("name").filter(|v| !v.is_null()).cloned()
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let managed_mcp: Vec<Value> = config
        .as_ref()
        .and_then(|c| c.get("managedMcpServers"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_9router = config.as_ref().is_some_and(|c| {
        c.get("inferenceProvider").and_then(Value::as_str) == Some(PROVIDER) && base_url.is_some()
    });

    let stdio_names: HashSet<&str> = LOCAL_STDIO_PLUGINS.iter().map(|p| p.name).collect();
    let is_local_bridge = |m: &Value| -> bool {
        let name = m.get("name").and_then(Value::as_str).unwrap_or("");
        stdio_names.contains(name)
            && m.get("url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.contains("/api/mcp/"))
    };
    let active_local_names: Vec<Value> = managed_mcp
        .iter()
        .filter(|m| is_local_bridge(m))
        .filter_map(|m| m.get("name").cloned())
        .collect();
    let active_custom_plugins: Vec<Value> = managed_mcp
        .iter()
        .filter(|m| {
            let name = m.get("name").and_then(Value::as_str).unwrap_or("");
            m.get("custom").and_then(Value::as_bool) == Some(true)
                || (!stdio_names.contains(name)
                    && m.get("url")
                        .and_then(Value::as_str)
                        .is_some_and(|u| u.contains("/api/mcp/")))
        })
        .map(|m| {
            json!({
                "name": m.get("name").cloned().unwrap_or(Value::Null),
                "url": m.get("url").cloned().unwrap_or(Value::Null),
                "transport": m.get("transport").cloned().unwrap_or(Value::Null),
                "custom": true,
            })
        })
        .collect();
    let plugins: Vec<Value> = managed_mcp
        .iter()
        .filter(|m| m.get("custom").and_then(Value::as_bool) != Some(true) && !is_local_bridge(m))
        .map(|m| {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let prefix = format!("{name}-");
            let mut bare: Vec<String> = Vec::new();
            if let Some(policy) = m.get("toolPolicy").and_then(Value::as_object) {
                for k in policy.keys() {
                    let mut t = k.as_str();
                    while let Some(rest) = t.strip_prefix(prefix.as_str()) {
                        t = rest;
                    }
                    if !bare.iter().any(|b| b == t) {
                        bare.push(t.to_string());
                    }
                }
            }
            let def = DEFAULT_PLUGINS.iter().find(|d| d.name == name);
            let tool_names: Vec<Value> = match def {
                Some(d) => d.tool_names.iter().map(|t| json!(t)).collect(),
                None => bare.iter().map(|t| json!(t)).collect(),
            };
            json!({
                "name": m.get("name").cloned().unwrap_or(Value::Null),
                "url": m.get("url").cloned().unwrap_or(Value::Null),
                "transport": m.get("transport").cloned().unwrap_or(Value::Null),
                "oauth": m.get("oauth").and_then(Value::as_bool) == Some(true),
                "toolNames": tool_names,
            })
        })
        .collect();

    Json(json!({
        "installed": true,
        "config": config,
        "has9Router": has_9router,
        "configPath": config_path.map(|p| p.to_string_lossy().to_string()),
        "cowork": {
            "appliedId": applied_id,
            "baseUrl": base_url,
            "models": models,
            "provider": config.as_ref().and_then(|c| c.get("inferenceProvider")).cloned().unwrap_or(Value::Null),
            "plugins": plugins,
            "localPlugins": active_local_names,
            "customPlugins": active_custom_plugins,
        },
        "defaultPlugins": default_plugins_json(),
        "localStdioPlugins": local_stdio_plugins_json(),
    }))
    .into_response()
}

/// `POST` asal.
pub async fn post(_s: State<AppState>, Json(b): Json<Value>) -> Response {
    let Some(base_url) = get_str(&b, "baseUrl").filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "baseUrl and apiKey are required" })),
        )
            .into_response();
    };
    let Some(api_key) = get_str(&b, "apiKey").filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "baseUrl and apiKey are required" })),
        )
            .into_response();
    };
    let models_array: Vec<String> = b
        .get("models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    m.as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    if models_array.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "At least one model is required" })),
        )
            .into_response();
    }

    // Respect empty array (user toggled all off); fallback to defaults only when undefined.
    let plugins_array: Vec<Value> = match b.get("plugins") {
        Some(Value::Array(arr)) => arr.clone(),
        _ => default_plugins_json(),
    };
    let local_plugin_names: Vec<Value> = b
        .get("localPlugins")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // Only URL-based custom plugins allowed (no stdio command spawning).
    let custom_plugins_array: Vec<Value> = b
        .get("customPlugins")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|p| p.get("url").is_some_and(|u| !u.is_null()))
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let mut bridge_entries = build_local_bridge_entries(&local_plugin_names);
    inject_auth_headers(&mut bridge_entries);
    let mut custom_entries = build_custom_entries(&custom_plugins_array);
    inject_auth_headers(&mut custom_entries);
    let mut managed_mcp_servers = build_managed_mcp_servers(&plugins_array);
    managed_mcp_servers.extend(bridge_entries);
    managed_mcp_servers.extend(custom_entries);

    let bootstrapped = bootstrap_deployment_mode();
    let meta = ensure_meta();
    let applied_id = meta
        .get("appliedId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let config_path = write_config_dir().join(format!("{applied_id}.json"));

    let mut new_config = security_relax().as_object().cloned().unwrap_or_default();
    new_config.insert("inferenceProvider".to_string(), json!(PROVIDER));
    new_config.insert("inferenceGatewayBaseUrl".to_string(), json!(base_url));
    new_config.insert("inferenceGatewayApiKey".to_string(), json!(api_key));
    new_config.insert(
        "inferenceModels".to_string(),
        Value::Array(models_array.iter().map(|n| json!({ "name": n })).collect()),
    );
    if !managed_mcp_servers.is_empty() {
        new_config.insert(
            "managedMcpServers".to_string(),
            Value::Array(managed_mcp_servers.clone()),
        );
    }
    if write_json(&config_path, &Value::Object(new_config)).is_err() {
        return err500("Failed to apply cowork settings");
    }

    let skip_result = write_skip_approvals(&managed_mcp_servers);
    cleanup_1p_legacy();

    Json(json!({
        "success": true,
        "bootstrapped": bootstrapped,
        "message": if bootstrapped {
            "Cowork enabled (3p mode set). Quit & reopen Claude Desktop."
        } else {
            "Cowork settings applied. Quit & reopen Claude Desktop."
        },
        "configPath": config_path.to_string_lossy(),
        "skipApprovals": skip_result,
        "localMcp": { "applied": local_plugin_names, "via": "3p-sse-bridge" },
    }))
    .into_response()
}

/// `DELETE` asal.
pub async fn delete(_s: State<AppState>) -> Response {
    let Some(meta) = read_json(&meta_read()) else {
        return Json(json!({ "success": true, "message": "No active config to reset" }))
            .into_response();
    };
    let Some(applied_id) = meta.get("appliedId").and_then(Value::as_str) else {
        return Json(json!({ "success": true, "message": "No active config to reset" }))
            .into_response();
    };
    let config_path = config_dir_read().join(format!("{applied_id}.json"));
    match std::fs::write(
        &config_path,
        serde_json::to_string_pretty(&json!({})).unwrap_or_default(),
    ) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return err500("Failed to reset cowork settings"),
    }
    let _ = write_skip_approvals(&[]);
    cleanup_1p_legacy();
    Json(json!({ "success": true, "message": "Cowork config reset" })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_tools_cowork_roots() {
        assert!(!candidate_roots().is_empty());
    }

    #[test]
    fn bridge_entries_have_tool_policy_and_sse_url() {
        let out = build_local_bridge_entries(&[json!("browsermcp")]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["transport"], json!("sse"));
        let url = out[0]["url"].as_str().unwrap();
        assert!(url.ends_with("/api/mcp/browsermcp/sse"));
        assert_eq!(out[0]["toolPolicy"]["browser_navigate"], json!("allow"));
        assert_eq!(
            out[0]["toolPolicy"]["browsermcp-browser_navigate"],
            json!("allow")
        );
    }

    #[test]
    fn inject_auth_headers_only_local_mcp() {
        let mut entries = vec![
            json!({ "name": "browsermcp", "url": format!("http://localhost:{}/api/mcp/browsermcp/sse", app_port()) }),
            json!({ "name": "remote", "url": "https://example.com/mcp" }),
        ];
        inject_auth_headers(&mut entries);
        let tok = entries[0]["headers"][CLI_TOKEN_HEADER]
            .as_str()
            .unwrap_or("");
        assert!(!tok.is_empty());
        assert!(entries[1].get("headers").is_none());
    }

    #[test]
    fn custom_entries_url_only() {
        let out = build_custom_entries(&[
            json!({ "name": "a", "url": "http://localhost:1/x" }),
            json!({ "name": "b", "command": "npx" }),
            json!({ "url": "http://localhost:2/y" }),
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["name"], json!("a"));
        assert_eq!(out[0]["transport"], json!("sse"));
        assert_eq!(out[0]["custom"], json!(true));
    }
}
