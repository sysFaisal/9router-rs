//! Port GET /api/providers/client (grup A 1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const SAFE_FIELDS: &[&str] = &[
    "id",
    "provider",
    "authType",
    "name",
    "email",
    "displayName",
    "priority",
    "globalPriority",
    "isActive",
    "defaultModel",
    "testStatus",
    "lastError",
    "lastErrorAt",
    "errorCode",
    "expiresAt",
    "lastUsedAt",
    "consecutiveUseCount",
    "createdAt",
    "updatedAt",
];
const SAFE_PSD_FIELDS: &[&str] = &[
    "baseUrl",
    "azureEndpoint",
    "deployment",
    "apiVersion",
    "accountId",
    "region",
    "projectId",
    "resourceUrl",
    "proxyPoolId",
    "connectionProxyEnabled",
    "connectionProxyUrl",
    "connectionNoProxy",
    "githubLogin",
    "githubName",
    "githubEmail",
    "githubUserId",
    "username",
    "firstName",
    "lastName",
    "authMethod",
    "authKind",
    "profileArn",
];
fn mask_name(name: &str) -> String {
    if name.len() <= 16 {
        return name.to_string();
    }
    let run = name
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .any(|s| s.len() >= 32);
    if run {
        format!("{}***", &name[..8.min(name.len())])
    } else {
        name.to_string()
    }
}
fn sanitize(c: &Value) -> Value {
    let mut o = serde_json::Map::new();
    for f in SAFE_FIELDS {
        if let Some(v) = c.get(*f) {
            o.insert(f.to_string(), v.clone());
        }
    }
    if let Some(n) = o.get("name").and_then(Value::as_str).map(mask_name) {
        o.insert("name".into(), json!(n));
    }
    if let Some(psd) = c.get("providerSpecificData") {
        let mut p = serde_json::Map::new();
        for f in SAFE_PSD_FIELDS {
            if let Some(v) = psd.get(*f) {
                p.insert(f.to_string(), v.clone());
            }
        }
        o.insert("providerSpecificData".into(), Value::Object(p));
    }
    Value::Object(o)
}
fn usage_supported(p: &str) -> bool {
    crate::registry::by_id(p)
        .and_then(|d| d.jget(&["features", "usage"]))
        .and_then(|v| v.as_bool())
        == Some(true)
}
fn usage_apikey(p: &str) -> bool {
    crate::registry::by_id(p)
        .and_then(|d| d.jget(&["features", "usageApikey"]))
        .and_then(|v| v.as_bool())
        == Some(true)
}
fn is_eligible(c: &Value) -> bool {
    let p = c.get("provider").and_then(Value::as_str).unwrap_or("");
    usage_supported(p)
        && (c.get("authType").and_then(Value::as_str) == Some("oauth")
            || crate::open_sse_services_minimax_code_lease::is_lease_connection(Some(c))
            || usage_apikey(p))
}
fn pinn(v: Option<&String>, fb: i64) -> i64 {
    v.and_then(|s| s.parse::<i64>().ok())
        .filter(|x| *x > 0)
        .unwrap_or(fb)
}
fn usage_order(p: &str, order: &[&'static str]) -> i64 {
    order
        .iter()
        .position(|x| *x == p)
        .map(|i| i as i64)
        .unwrap_or(-1)
}
pub async fn get(
    s: State<AppState>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    // ponytail: backfillCodexEmails — registry OAuth crate-root sudah menyediakan backfill_codex_emails; patch DB diterapkan fail-soft di sini.
    let all = match crate::db::repos::connectionsRepo::get_provider_connections(&s.db, &json!({}))
        .await
    {
        Ok(c) => c,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"Failed to fetch providers"})),
            )
                .into_response()
        }
    };
    let patches = crate::oauth::providers::index::backfill_codex_emails(&all);
    for (id, patch) in patches {
        let _ =
            crate::db::repos::connectionsRepo::update_provider_connection(&s.db, &id, &patch).await;
    }
    let provider = q.get("provider").map(|s| s.as_str()).unwrap_or("all");
    let account_status = q.get("accountStatus").map(|s| s.as_str()).unwrap_or("all");
    let sort = q.get("sort").map(|s| s.as_str()).unwrap_or("priority");
    let page = pinn(q.get("page"), 1);
    let page_size = pinn(q.get("pageSize"), 20).min(500);
    let eligible: Vec<Value> = all.iter().filter(|c| is_eligible(c)).cloned().collect();
    let mut provider_options: Vec<String> = eligible
        .iter()
        .filter_map(|c| {
            c.get("provider")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    provider_options.sort();
    provider_options.dedup();
    let order: Vec<&'static str> = crate::registry::all()
        .iter()
        .filter(|d| d.jget(&["features", "usage"]).and_then(|v| v.as_bool()) == Some(true))
        .map(|d| d.id)
        .collect();
    let mut filtered: Vec<Value> = eligible
        .iter()
        .filter(|c| {
            provider == "all" || c.get("provider").and_then(Value::as_str) == Some(provider)
        })
        .filter(|c| match account_status {
            "active" => c.get("isActive").and_then(Value::as_bool).unwrap_or(true),
            "inactive" => !c.get("isActive").and_then(Value::as_bool).unwrap_or(true),
            _ => true,
        })
        .cloned()
        .collect();
    if sort == "provider" {
        filtered.sort_by(|a, b| {
            let pa = a.get("provider").and_then(Value::as_str).unwrap_or("");
            let pb = b.get("provider").and_then(Value::as_str).unwrap_or("");
            usage_order(pa, &order)
                .cmp(&usage_order(pb, &order))
                .then_with(|| pa.cmp(pb))
        });
    } else {
        filtered.sort_by(|a, b| {
            let pa = a
                .get("priority")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX);
            let pb = b
                .get("priority")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX);
            pa.cmp(&pb).then_with(|| {
                a.get("provider")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .cmp(b.get("provider").and_then(Value::as_str).unwrap_or(""))
            })
        });
    }
    let total = filtered.len() as i64;
    let total_pages = (total + page_size - 1) / page_size.max(1);
    let total_pages = total_pages.max(1);
    let cur = page.min(total_pages);
    let off = ((cur - 1) * page_size) as usize;
    let ps = page_size as usize;
    let page_conns: Vec<Value> = filtered.iter().skip(off).take(ps).map(sanitize).collect();
    Json(json!({"connections":page_conns,"providerOptions":provider_options,"pagination":{"page":cur,"pageSize":page_size,"total":total,"totalPages":total_pages},"totals":{"eligibleConnections":eligible.len(),"providerFilteredConnections":filtered.len()}})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_mask() {
        assert_eq!(mask_name("short"), "short");
    }
}
