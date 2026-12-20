//! Port GET /api/providers/kilo/free-models (cache 1 jam 1:1 dari 9router).
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
static CACHE: Mutex<Option<(Vec<Value>, u64)>> = Mutex::new(None);
const CACHE_TTL_MS: u64 = 60 * 60 * 1000;
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
pub async fn get() -> Response {
    let now = now_ms();
    {
        let g = CACHE.lock().unwrap();
        if let Some((m, ts)) = &*g {
            if now.saturating_sub(*ts) < CACHE_TTL_MS {
                return Json(json!({"models":m,"cached":true})).into_response();
            }
        }
    }
    let fetch_res:Result<Vec<Value>,String>=async{
   let r=reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build().map_err(|e|e.to_string())?.get("https://api.kilo.ai/api/gateway/models").header("Accept","application/json").send().await.map_err(|e|e.to_string())?;
   if !r.status().is_success(){return Err(format!("Kilo API returned {}",r.status().as_u16()));}
   let j:Value=r.json().await.map_err(|e|e.to_string())?;
   let all=j.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
   Ok(all.iter().filter(|m|m.get("isFree").and_then(Value::as_bool)==Some(true)).map(|m|json!({"id":m.get("id").cloned().unwrap_or(Value::Null),"name":m.get("name").cloned().unwrap_or(Value::Null),"isFree":true,"context_length":m.get("context_length").cloned().unwrap_or(json!(0))})).collect())
 }.await;
    match fetch_res {
        Ok(models) => {
            *CACHE.lock().unwrap() = Some((models.clone(), now));
            Json(json!({"models":models,"cached":false})).into_response()
        }
        Err(e) => {
            let g = CACHE.lock().unwrap();
            if let Some((m, _)) = &*g {
                return Json(json!({"models":m,"cached":true,"warning":e})).into_response();
            }
            (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({"models":[],"error":format!("Failed to fetch Kilo models: {e}")})),
            )
                .into_response()
        }
    }
}
