//! ponytail: TOML (confbox) presisi belum terport; GET baca isi mentah, POST/DELETE seam fail-closed 501. Butuh crate `toml` (cache lokal tersedia, lihat worker_done).
use axum::{extract::State,response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use crate::AppState; use super::super::common::*;
fn path()->std::path::PathBuf{jpath(&[".codewhale/config.toml"]).with_file_name(std::path::Path::new(".codewhale/config.toml").file_name().unwrap())}
pub async fn get(_s:State<AppState>)->Response{if !(which("codewhale",npm_path_env()).await||exists(&path())){return Json(json!({"installed":false,"config":null,"message":"CodeWhale CLI is not installed"})).into_response();}let c=std::fs::read_to_string(path()).ok();Json(json!({"installed":true,"config":c.as_deref().map(|v|toml_parse(v)),"has9Router":c.as_deref().map(|v|v.contains("managed by 9Router")).unwrap_or(false),"configPath":path().to_string_lossy()})).into_response()}
pub async fn post(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":{"message":"TOML apply belum terport (ponytail seam)"}}))).into_response()}
pub async fn delete(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":{"message":"TOML reset belum terport (ponytail seam)"}}))).into_response()}
#[cfg(test)] mod tests{use super::*;#[test]fn cli_tools_codewhale_settings_path(){assert!(path().extension().map(|e|e=="toml").unwrap_or(false));}}
