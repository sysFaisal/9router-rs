//! ponytail: port dari 9router `open-sse/providers/registry/exa.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "exa";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "exa",
    fields: &[("id", Value::Str("exa")), ("alias", Value::Str("exa")), ("display", Value::Obj(&[("name", Value::Str("Exa")), ("icon", Value::Str("manage_search")), ("color", Value::Str("#2563EB")), ("textIcon", Value::Str("EX")), ("website", Value::Str("https://exa.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://dashboard.exa.ai/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch"), Value::Str("webFetch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.exa.ai/search")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.007)), ("freeMonthlyQuota", Value::Float(1000.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(100.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))])), ("fetchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.exa.ai/contents")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.001)), ("freeMonthlyQuota", Value::Float(1000.0)), ("formats", Value::Arr(&[Value::Str("text"), Value::Str("markdown")])), ("maxCharacters", Value::Float(100000.0)), ("timeoutMs", Value::Float(15000.0))]))],
};
