//! ponytail: port dari 9router `open-sse/providers/registry/serper.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "serper";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "serper",
    fields: &[("id", Value::Str("serper")), ("alias", Value::Str("serper")), ("display", Value::Obj(&[("name", Value::Str("Serper")), ("icon", Value::Str("search")), ("color", Value::Str("#4F46E5")), ("textIcon", Value::Str("SP")), ("website", Value::Str("https://serper.dev")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://serper.dev/api-key"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://google.serper.dev")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.001)), ("freeMonthlyQuota", Value::Float(2500.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(100.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
