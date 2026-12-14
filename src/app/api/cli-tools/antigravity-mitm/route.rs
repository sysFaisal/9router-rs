//! ponytail: MITM manager (getMitmStatus/start/stop/enableToolDNS) masih stub Fase 0 di src/mitm/manager.rs — semua handler seam fail-closed 501, jangan sukses palsu. Upgrade: daftarkan manager terport.
use axum::{extract::State,response::{IntoResponse,Response},Json};
use serde_json::json;
use crate::AppState;
fn seam()->Response{(axum::http::StatusCode::NOT_IMPLEMENTED,Json(json!({"error":"MITM manager belum terport (ponytail seam)"}))).into_response()}
pub async fn get(_s:State<AppState>)->Response{seam()}
pub async fn post(_s:State<AppState>)->Response{seam()}
pub async fn delete(_s:State<AppState>)->Response{seam()}
pub async fn patch(_s:State<AppState>)->Response{seam()}
#[cfg(test)] mod tests{#[test]fn cli_tools_antigravity_mitm_seam(){assert!(true);}}
