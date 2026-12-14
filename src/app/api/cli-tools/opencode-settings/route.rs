//! Port opencode-settings (JSON penuh). ponytail: effort variants dari getThinkingLevels (stub Fase 0) dilewati — upgrade saat thinkingLevels terport.
//! ponytail: ALIAS_TO_PROVIDER_ID untuk variants dilewati bersama seam di atas.
use axum::{extract::{Query,State},response::{IntoResponse,Response},Json};
use serde_json::{json,Value};
use std::collections::HashMap;
use crate::AppState; use super::super::common::*; use super::super::resolveApiKey::resolve_cli_api_key;
fn dir()->std::path::PathBuf{jpath(&[".config/opencode"])} fn path()->std::path::PathBuf{dir().join("opencode.json")}
pub async fn get(_s:State<AppState>)->Response{if !(which("opencode",npm_path_env()).await||exists(&path())){return Json(json!({"installed":false,"config":null,"message":"OpenCode CLI is not installed"})).into_response();}let c=read_json(&path());let pc=c.as_ref().and_then(|v|v.get("provider")).and_then(|p|p.get("9router"));let models=pc.and_then(|p|p.get("models")).and_then(Value::as_object).map(|m|m.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();let active=c.as_ref().and_then(|v|v.get("model")).and_then(Value::as_str).and_then(|s|s.strip_prefix("9router/")).map(|s|s.to_string());Json(json!({"installed":true,"config":c,"has9Router":pc.is_some(),"configPath":path().to_string_lossy(),"opencode":{"models":models,"activeModel":active,"baseURL":pc.and_then(|p|p.get("options")).and_then(|o|o.get("baseURL")).cloned()}})).into_response()}
pub async fn post(s:State<AppState>,Json(b):Json<Value>)->Response{let base=get_str(&b,"baseUrl").unwrap_or("");let mut models:Vec<String>=b.get("models").and_then(Value::as_array).map(|a|a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();if models.is_empty(){if let Some(m)=get_str(&b,"model"){models.push(m.to_string());}}if base.is_empty()||models.is_empty(){return (axum::http::StatusCode::BAD_REQUEST,Json(json!({"error":"baseUrl and at least one model are required"}))).into_response();}let mut cfg=read_json(&path()).unwrap_or(json!({}));let key=resolve_cli_api_key(&s.db,get_str(&b,"apiKey")).await;let sub=get_str(&b,"subagentModel").unwrap_or(&models[0]).to_string();let cm=cfg.as_object_mut().unwrap();let prov=cm.entry("provider").or_insert_with(||json!({}));let entry=prov.as_object_mut().unwrap().entry("9router").or_insert_with(||json!({"npm":"@ai-sdk/openai-compatible","options":{},"models":{}}));let em=entry.as_object_mut().unwrap();let opts=em.entry("options").or_insert_with(||json!({}));opts.as_object_mut().unwrap().insert("baseURL".into(),json!(ensure_v1(base)));opts.as_object_mut().unwrap().insert("apiKey".into(),json!(key));let mm=em.entry("models").or_insert_with(||json!({}));for m in &models{if !m.is_empty(){mm.as_object_mut().unwrap().insert(m.clone(),json!({"name":m,"modalities":{"input":["text","image"],"output":["text"]}}));}}let active=get_str(&b,"activeModel");if active==Some(""){cm.insert("model".into(),json!(""));}else{let fin=active.unwrap_or(&models[0]);if !fin.is_empty(){cm.insert("model".into(),json!(format!("9router/{fin}")));}}let agent=cm.entry("agent").or_insert_with(||json!({}));agent.as_object_mut().unwrap().insert("explorer".into(),json!({"description":"Fast explorer subagent for codebase exploration","mode":"subagent","model":format!("9router/{sub}")}));if write_json(&path(),&Value::Object(cm.clone())).is_err(){return (axum::http::StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"Failed to apply settings"}))).into_response();}Json(json!({"success":true,"message":"OpenCode settings applied successfully!","configPath":path().to_string_lossy()})).into_response()}
pub async fn patch(_s:State<AppState>,Json(b):Json<Value>)->Response{if !path().exists(){return Json(json!({"success":true,"message":"No config file found"})).into_response();}let mut cfg=read_json_strict(&path()).unwrap_or(json!({}));if truthy(&b,"clearActiveModel"){let is9=cfg.get("model").and_then(Value::as_str).map(|s|s.starts_with("9router/")).unwrap_or(false);if is9{cfg.as_object_mut().unwrap().insert("model".into(),json!(""));}}let _=write_json(&path(),&cfg);Json(json!({"success":true,"message":"Settings updated"})).into_response()}
pub async fn delete(_s:State<AppState>,Query(q):Query<HashMap<String,String>>)->Response{
    if !path().exists(){return Json(json!({"success":true,"message":"No config file to reset"})).into_response();}
    let mut cfg=read_json_strict(&path()).unwrap_or(json!({}));
    let remove=q.get("model").cloned();
    let mut msg="9Router settings removed from OpenCode".to_string();
    let cm=cfg.as_object_mut().unwrap();
    if let Some(m)=&remove{
        let has_models=cm.get("provider").and_then(|p|p.get("9router")).and_then(|p9|p9.get("models")).map(|x|x.is_object()).unwrap_or(false);
        if has_models{
            let prov_empty={
                let prov=cm.get_mut("provider").and_then(Value::as_object_mut).unwrap();
                let p9=prov.get_mut("9router").and_then(Value::as_object_mut).unwrap();
                let models=p9.get_mut("models").and_then(Value::as_object_mut).unwrap();
                models.remove(m);
                models.is_empty()
            };
            if prov_empty{
                if let Some(prov)=cm.get_mut("provider").and_then(Value::as_object_mut){prov.remove("9router");}
                if cm.get("model").and_then(Value::as_str).map(|s|s.starts_with("9router/")).unwrap_or(false){cm.remove("model");}
            } else if cm.get("model").and_then(Value::as_str).map(|s|s==format!("9router/{m}").as_str()).unwrap_or(false){
                let first=cm.get("provider").and_then(|p|p.get("9router")).and_then(|p9|p9.get("models")).and_then(Value::as_object).and_then(|mm|mm.keys().next().cloned());
                if let Some(f)=first{cm.insert("model".into(),json!(format!("9router/{f}")));}
            }
        }
        msg=format!("Model \"{m}\" removed");
    } else {
        if let Some(prov)=cm.get_mut("provider").and_then(Value::as_object_mut){prov.remove("9router");}
        if cm.get("model").and_then(Value::as_str).map(|s|s.starts_with("9router/")).unwrap_or(false){cm.remove("model");}
    }
    let agent_model=cm.get("agent").and_then(|a|a.get("explorer")).and_then(|e|e.get("model")).and_then(Value::as_str).map(|s|s.starts_with("9router/")).unwrap_or(false);
    if agent_model{
        if let Some(a)=cm.get_mut("agent").and_then(Value::as_object_mut){a.remove("explorer");}
        let agent_empty=cm.get("agent").and_then(Value::as_object).map(|a|a.is_empty()).unwrap_or(false);
        if agent_empty{cm.remove("agent");}
    }
    let _=write_json(&path(),&cfg);
    Json(json!({"success":true,"message":msg})).into_response()
}
#[cfg(test)] mod tests{use super::*;#[test]fn cli_tools_opencode_path(){assert!(path().ends_with("opencode.json"));}}
