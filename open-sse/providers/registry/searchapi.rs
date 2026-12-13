//! ponytail: port dari 9router `open-sse/providers/registry/searchapi.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "searchapi";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "searchapi",
    fields: &[("id", Value::Str("searchapi")), ("alias", Value::Str("searchapi")), ("display", Value::Obj(&[("name", Value::Str("SearchAPI")), ("icon", Value::Str("search")), ("color", Value::Str("#0EA5A4")), ("textIcon", Value::Str("SA")), ("website", Value::Str("https://www.searchapi.io")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.searchapi.io/dashboard"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://www.searchapi.io/api/v1/search")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("api_key")), ("costPerQuery", Value::Float(0.004)), ("freeMonthlyQuota", Value::Float(100.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(100.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
