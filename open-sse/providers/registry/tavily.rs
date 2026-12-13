//! ponytail: port dari 9router `open-sse/providers/registry/tavily.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "tavily";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "tavily",
    fields: &[("id", Value::Str("tavily")), ("alias", Value::Str("tavily")), ("display", Value::Obj(&[("name", Value::Str("Tavily")), ("icon", Value::Str("search")), ("color", Value::Str("#5B21B6")), ("textIcon", Value::Str("TV")), ("website", Value::Str("https://tavily.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://app.tavily.com/home"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch"), Value::Str("webFetch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.tavily.com/search")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.008)), ("freeMonthlyQuota", Value::Float(1000.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(20.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))])), ("fetchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.tavily.com/extract")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.008)), ("freeMonthlyQuota", Value::Float(1000.0)), ("formats", Value::Arr(&[Value::Str("markdown"), Value::Str("text")])), ("maxCharacters", Value::Float(100000.0)), ("timeoutMs", Value::Float(15000.0))]))],
};
