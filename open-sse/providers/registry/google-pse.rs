//! ponytail: port dari 9router `open-sse/providers/registry/google-pse.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "google-pse";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "google-pse",
    fields: &[("id", Value::Str("google-pse")), ("alias", Value::Str("gpse")), ("display", Value::Obj(&[("name", Value::Str("Google PSE")), ("icon", Value::Str("search")), ("color", Value::Str("#4285F4")), ("textIcon", Value::Str("GP")), ("website", Value::Str("https://programmablesearchengine.google.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://programmablesearchengine.google.com/controlpanel/create"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://www.googleapis.com/customsearch/v1")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("key")), ("costPerQuery", Value::Float(0.005)), ("freeMonthlyQuota", Value::Float(3000.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(10.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
