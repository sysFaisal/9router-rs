//! ponytail: port dari 9router `open-sse/providers/registry/searxng.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: dinamis di asal (shared.js / helper), dikonstankan di sini — nilai hasil evaluasi JS asal.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "searxng";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "searxng",
    fields: &[("id", Value::Str("searxng")), ("alias", Value::Str("searxng")), ("display", Value::Obj(&[("name", Value::Str("SearXNG")), ("icon", Value::Str("saved_search")), ("color", Value::Str("#3B82F6")), ("textIcon", Value::Str("SX")), ("website", Value::Str("https://docs.searxng.org"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("noAuth", Value::Bool(true)), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:8888/search")), ("method", Value::Str("GET")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("costPerQuery", Value::Float(0.0)), ("freeMonthlyQuota", Value::Float(999999.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(50.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(180000.0))]))],
};
