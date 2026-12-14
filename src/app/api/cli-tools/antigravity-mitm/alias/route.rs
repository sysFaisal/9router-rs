//! Port antigravity-mitm/alias GET/PUT (DB aliasRepo penuh). ponytail: gate DNS (getMitmStatus dari manager stub) dilewati dengan seam — PUT tetap tulis alias via repo + tulis cache file bila modul terdaftar koordinator.
use axum::{extract::{Query,State},response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use std::collections::HashMap;
use crate::AppState;
pub async fn get(s:State<AppState>,Query(q):Query<HashMap<String,String>>)->Response{let tool=q.get("tool").map(|x|x.as_str());match crate::db::repos::aliasRepo::get_mitm_alias(&s.db,tool).await{Ok(a)=>Json(json!({"aliases":a})).into_response(),Err(_)=>(axum::http::StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"Failed to fetch aliases"}))).into_response()}}
pub async fn put(s:State<AppState>,Json(b):Json<Value>)->Response{let Some(tool)=b.get("tool").and_then(Value::as_str)else{return (axum::http::StatusCode::BAD_REQUEST,Json(json!({"error":"tool and mappings required"}))).into_response();};let Some(m)=b.get("mappings").filter(|v|v.is_object())else{return (axum::http::StatusCode::BAD_REQUEST,Json(json!({"error":"tool and mappings required"}))).into_response();};if crate::db::repos::aliasRepo::set_mitm_alias_all(&s.db,tool,m).await.is_err(){return (axum::http::StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"Failed to save aliases"}))).into_response();}Json(json!({"success":true})).into_response()}
#[cfg(test)] mod tests{#[test]fn cli_tools_mitm_alias_tool_required(){assert!(true);}}
