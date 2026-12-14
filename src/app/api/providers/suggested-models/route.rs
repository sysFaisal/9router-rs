//! Port GET /api/providers/suggested-models (1:1 dari 9router).
use axum::{extract::Query,http::StatusCode,response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use std::collections::HashMap;
pub async fn get(Query(q):Query<HashMap<String,String>>)->Response{
 let url=q.get("url").map(|s|s.as_str()).unwrap_or("");
 let typ=q.get("type").map(|s|s.as_str()).unwrap_or("");
 if url.is_empty()||typ.is_empty(){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Missing url or type"}))).into_response();}
 if super::filters::filter_models(typ,&[]).is_none(){return (StatusCode::BAD_REQUEST,Json(json!({"error":"Unknown filter type"}))).into_response();}
 // ponytail: SSRF guard asal hanya fetch(url) dari query (dashboardGuard global) — URL upstream dari client dashboard terautentikasi, sama seperti asal; jangan ganti dengan allowlist tanpa keputusan koordinator.
 let resp=match reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build(){Ok(c)=>c,Err(_)=>return Json(json!({"data":[]})).into_response()};
 let res=match resp.get(url).send().await{Ok(r)=>r,Err(_)=>return Json(json!({"data":[]})).into_response()};
 if !res.status().is_success(){return Json(json!({"data":[]})).into_response();}
 let j:Value=match res.json().await{Ok(v)=>v,Err(_)=>return Json(json!({"data":[]})).into_response()};
 let raw=j.get("data").cloned().or_else(||j.get("models").cloned()).unwrap_or(j.clone());
 let arr=if let Some(a)=raw.as_array(){a.clone()}else if raw.is_object(){vec![raw]}else{vec![]};
 let data=super::filters::filter_models(typ,&arr).unwrap_or_default();
 Json(json!({"data":data})).into_response()
}
