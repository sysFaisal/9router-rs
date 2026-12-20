//! Port codex-profiles (file TOML per profil di ~/.codex/profiles/<name>.toml; builder dari codexConfig.vue kartu CodexToolCard).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::{Query, State},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn dir() -> std::path::PathBuf {
    jpath(&[".codex/profiles"])
}
fn profile_path(name: &str) -> std::path::PathBuf {
    dir().join(format!("{name}.toml"))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !name.starts_with('-')
}
fn build_profile_toml(name: &str, model: &str) -> String {
    format!(
        "# codex -p {name}\nmodel = \"{}\"\nmodel_provider = \"9router\"\n",
        model.replace('\\', "\\\\").replace('"', "\\\"")
    )
}
fn err400(msg: &str) -> Response {
    (
        axum::http::StatusCode::BAD_REQUEST,
        Json(json!({"error": msg})),
    )
        .into_response()
}
fn err500(msg: &str) -> Response {
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": msg})),
    )
        .into_response()
}

pub async fn get(_s: State<AppState>) -> Response {
    let mut names = vec![];
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.ends_with(".toml") {
                names.push(n.trim_end_matches(".toml").to_string());
            }
        }
    }
    names.sort();
    Json(json!({"profiles": names})).into_response()
}

pub async fn post(_s: State<AppState>, Json(body): Json<Value>) -> Response {
    let name = get_str(&body, "name").unwrap_or("").trim();
    let model = get_str(&body, "model").unwrap_or("").trim();
    if !valid_name(name) {
        return err400("nama profil tidak valid (huruf/angka/-/_, maks 64 karakter)");
    }
    if model.is_empty() {
        return err400("model wajib diisi");
    }
    let p = profile_path(name);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&p, build_profile_toml(name, model)) {
        return err500(&format!("Gagal menyimpan profil Codex: {e}"));
    }
    restrict(&p);
    Json(json!({"success": true, "message": "Profile saved successfully"})).into_response()
}

pub async fn delete(
    _s: State<AppState>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let name = q.get("name").map(|s| s.trim()).unwrap_or("");
    if !valid_name(name) {
        return err400("nama profil tidak valid");
    }
    let p = profile_path(name);
    if !p.exists() {
        return Json(json!({"success": true, "message": "Profile not found"})).into_response();
    }
    if let Err(e) = std::fs::remove_file(&p) {
        return err500(&format!("Gagal menghapus profil Codex: {e}"));
    }
    Json(json!({"success": true, "message": "Profile deleted successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_codex_profiles_dir() {
        assert!(dir().ends_with("profiles"));
    }
    #[test]
    fn profile_toml_matches_vue_builder() {
        let s = build_profile_toml("claude", "cc/claude-sonnet-4-5");
        assert_eq!(
            s,
            "# codex -p claude\nmodel = \"cc/claude-sonnet-4-5\"\nmodel_provider = \"9router\"\n"
        );
        let parsed: toml::Value = toml::from_str(&s).unwrap();
        assert_eq!(
            parsed.get("model").and_then(|v| v.as_str()),
            Some("cc/claude-sonnet-4-5")
        );
    }
    #[test]
    fn reject_traversal_names() {
        assert!(valid_name("claude"));
        assert!(!valid_name("../evil"));
        assert!(!valid_name("a/b"));
        assert!(!valid_name(""));
        assert!(!valid_name("-x"));
        assert!(!valid_name("a b"));
    }
}
