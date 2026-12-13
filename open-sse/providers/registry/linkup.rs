//! ponytail: port dari 9router `open-sse/providers/registry/linkup.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "linkup";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "linkup",
    fields: &[("id", Value::Str("linkup")), ("alias", Value::Str("linkup")), ("display", Value::Obj(&[("name", Value::Str("Linkup")), ("icon", Value::Str("link")), ("color", Value::Str("#0EA5E9")), ("textIcon", Value::Str("LK")), ("website", Value::Str("https://linkup.so")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://app.linkup.so/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.linkup.so/v1/search")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.005)), ("freeMonthlyQuota", Value::Float(1000.0)), ("searchTypes", Value::Arr(&[Value::Str("web")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(50.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
