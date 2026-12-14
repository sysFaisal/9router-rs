//! Port GET /api/providers/suggested-models (1:1 dari 9router).
use axum::{extract::Query,http::StatusCode,response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use std::collections::HashMap;
pub async fn get(Query(q):Query<HashMap<String,String>>)->Response{
 let url=q.get("url").map(|s|s.as_str()).unwrap_or("");
 let typ=q.get("type").map(|s|s.as_str()).unwrap_or("");
 if url.is_empty()||typ.is_empty(){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Missing url or type"}))).into_response();}
 if super::filters::filter_models(typ,&[]).is_none(){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Unknown filter type"}))).into_response();}
 // ponytail: SSRF guard (assertPublicUrl/isLocalRequest) belum terport — URL dari
 // query tidak boleh langsung di-fetch (fail-closed {data:[]} sama seperti jalur
 // gagal-fetch asal). Upgrade: validasi URL publik terport lalu fetch di sini.
 let _ = url;
 Json(json!({"data":[]})).into_response()
}
