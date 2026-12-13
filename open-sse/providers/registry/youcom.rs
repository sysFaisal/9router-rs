//! ponytail: port dari 9router `open-sse/providers/registry/youcom.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "youcom";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "youcom",
    fields: &[("id", Value::Str("youcom")), ("alias", Value::Str("youcom")), ("display", Value::Obj(&[("name", Value::Str("You.com Search")), ("icon", Value::Str("search")), ("color", Value::Str("#7C3AED")), ("textIcon", Value::Str("YC")), ("website", Value::Str("https://you.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://api.you.com"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://ydc-index.io/v1/search")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.005)), ("freeMonthlyQuota", Value::Float(0.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(100.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
