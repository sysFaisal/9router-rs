//! Port dari 9router `src/sse/services/systemoneRouter.js` — evaluasi
//! System One decision in-process untuk combo smart.
//! JS name mapping: resolveSmartChoice -> resolve_smart_choice.
//! Tidak pernah throw: state/credentials/timeout/upstream gagal -> None
//! (combo dispatch fail-open ke urutan standar).
//!
//! Seam DB: `&DbPool` ditambahkan ke signature (pola repo).
//!
//! ponytail: timeout JS `Promise.race` + `setTimeout` menjadi
//! `tokio::time::timeout`.

#![allow(dead_code)]

use std::time::Duration;

use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::open_sse_handlers_systemone_core::{
    handle_systemone_core, SystemoneModelInfo, SystemoneResult,
};
use crate::open_sse_services_systemone_router::{
    build_choice_criteria, extract_prompt_state, parse_system_one_route_answer,
    SystemOneRouteAnswer, DEFAULT_SYSTEMONE_ROUTER_MODEL, DEFAULT_SYSTEMONE_TIMEOUT_MS,
};
use crate::sse_services::auth::get_provider_credentials;
use crate::sse_services::model::get_model_info;
use crate::sse_services::token_refresh::check_and_refresh_token;

/// `resolveSmartChoice({ body, models, routerModel, timeoutMs })` asal.
pub async fn resolve_smart_choice(
    db: &DbPool,
    body: &Value,
    models: &[String],
    router_model: Option<&str>,
    timeout_ms: Option<u64>,
) -> Option<SystemOneRouteAnswer> {
    if models.len() <= 1 {
        return None;
    }
    let target_model = router_model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_SYSTEMONE_ROUTER_MODEL)
        .trim()
        .to_string();
    let timeout = timeout_ms.unwrap_or(DEFAULT_SYSTEMONE_TIMEOUT_MS);

    let state = extract_prompt_state(Some(body), None);
    if state.is_empty() {
        tracing::debug!("[COMBO] smart-router: empty prompt state, skipping classification");
        return None;
    }
    let criteria = build_choice_criteria(Some(models));
    if criteria.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return None;
    }

    let info = match get_model_info(db, &target_model).await {
        Ok(i) => i,
        Err(e) => {
            tracing::warn!("[COMBO] smart-router: evaluation aborted ({e})");
            return None;
        }
    };
    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        tracing::warn!("[COMBO] smart-router: unrecognized router model \"{target_model}\"");
        return None;
    };

    let credentials = match get_provider_credentials(db, &provider, &[], Some(&model), None).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("[COMBO] smart-router: evaluation aborted ({e})");
            return None;
        }
    };
    let Some(credentials) = credentials else {
        tracing::warn!("[COMBO] smart-router: no credentials available for router provider \"{provider}\"");
        return None;
    };

    let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;
    let systemone_body = json!({
        "model": model,
        "state": state,
        "questions": {
            "route": {
                "type": "choice",
                "instructions": "Which of these configured models is the most appropriate for this request?",
                "criteria": criteria,
            }
        },
    });
    let model_info = SystemoneModelInfo {
        provider: provider.clone(),
        model: model.clone(),
        ..Default::default()
    };

    let result = match tokio::time::timeout(
        Duration::from_millis(timeout),
        handle_systemone_core(&systemone_body, &model_info, &refreshed, None, Some(std::future::ready(()))),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => {
            tracing::warn!("[COMBO] smart-router: evaluation aborted (System One router timed out after {timeout}ms)");
            return None;
        }
    };

    let (body_json, status) = match &result {
        SystemoneResult::Ok { body, .. } => (body.clone(), 200u16),
        SystemoneResult::Err(e) => (Value::Null, e.status),
    };
    if matches!(result, SystemoneResult::Err(_)) {
        tracing::warn!("[COMBO] smart-router: evaluation failed ({status})");
        return None;
    }
    let route = parse_system_one_route_answer(Some(&body_json));
    match route {
        Some(r) if !r.choice.is_empty() => Some(r),
        _ => {
            tracing::warn!("[COMBO] smart-router: response missing valid route choice");
            None
        }
    }
}

pub fn module_name() -> &'static str {
    "src/sse/services/systemoneRouter.js"
}
