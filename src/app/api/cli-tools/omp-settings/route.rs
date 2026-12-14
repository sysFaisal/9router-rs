//! ponytail: models.yml YAML belum terport (butuh crate yaml di worker_done); GET cek instalasi, POST/DELETE seam fail-closed 501.
use axum::{extract::State,response::{IntoResponse,Response},Json};
use serde_json::json;
use crate::AppState; use super::super::common::*;
fn path()->std::path::PathBuf{jpath(&[".omp/agent/models.yml"])}
pub async fn get(_s:State<AppState>)->Response{if !(which("omp",None).await||exists(&path())){return Json(json!({"installed":false,"config":null,"message":"Oh My Pi is not installed"})).into_response();}let c=std::fs::read_to_string(path()).unwrap_or_default();Json(json!({"installed":true,"config":null,"has9Router":c.contains("9router"),"configPath":path().to_string_lossy()})).into_response()}
pub async fn post(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":{"message":"YAML apply belum terport (ponytail seam)"}}))).into_response()}
pub async fn delete(_s:State<AppState>)->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":{"message":"YAML reset belum terport (ponytail seam)"}}))).into_response()}
#[cfg(test)] mod tests{use super::*;#[test]fn cli_tools_omp_path(){assert!(path().ends_with("models.yml"));}}
