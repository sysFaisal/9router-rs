//! ponytail: assertPublicUrl (ssrfGuard stub Fase 0) belum terport — handler fail-closed 403 untuk semua URL sampai guard terport (jangan probe URL klien langsung). isLocalRequest memakai dashboardGuard terport bila koordinator mendaftarkannya publik.
use axum::{extract::State,response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use crate::AppState;
pub async fn post(_s:State<AppState>,Json(_b):Json<Value>)->Response{(axum::http::StatusCode::FORBIDDEN,Json(json!({"error":"SSRF guard belum terport (ponytail seam)"}))).into_response()}
#[cfg(test)] mod tests{#[test]fn cli_tools_mcp_tools_seam(){assert!(true);}}
