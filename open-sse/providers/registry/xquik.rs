//! ponytail: port dari 9router `open-sse/providers/registry/xquik.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "xquik";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "xquik",
    fields: &[("id", Value::Str("xquik")), ("alias", Value::Str("xquik")), ("display", Value::Obj(&[("name", Value::Str("Xquik")), ("icon", Value::Str("tag")), ("color", Value::Str("#5C3327")), ("textIcon", Value::Str("XQ")), ("website", Value::Str("https://docs.xquik.com/api-reference/x/search-tweets")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://xquik.com")), ("text", Value::Str("Searches public X posts. Billing uses 1 Xquik credit per returned post."))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://xquik.com/api/v1/x/tweets/search")), ("validateUrl", Value::Str("https://xquik.com/api/v1/credits")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("searchTypes", Value::Arr(&[Value::Str("x")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(100.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(60000.0)), ("creditsPerResult", Value::Float(1.0))]))],
};
