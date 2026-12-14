//! ponytail: profil Codex = file TOML per profil (confbox belum terport). GET list nama file; POST/DELETE seam fail-closed 501.
use axum::{extract::State,response::{IntoResponse,Response},Json};
use serde_json::json;
use crate::AppState; use super::super::common::*;
fn dir()->std::path::PathBuf{jpath(&[".codex/profiles"])}
pub async fn get(_s:State<AppState>)->Response{let mut names=vec![];if let Ok(rd)=std::fs::read_dir(dir()){for e in rd.flatten(){let n=e.file_name().to_string_lossy().to_string();if n.ends_with(".toml"){names.push(n.trim_end_matches(".toml").to_string());}}}names.sort();Json(json!({"profiles":names})).into_response()}
pub async fn post(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":"TOML profile save belum terport (ponytail seam)"}))).into_response()}
pub async fn delete(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":"TOML profile delete belum terport (ponytail seam)"}))).into_response()}
#[cfg(test)] mod tests{use super::*;#[test]fn cli_tools_codex_profiles_dir(){assert!(dir().ends_with("profiles"));}}
