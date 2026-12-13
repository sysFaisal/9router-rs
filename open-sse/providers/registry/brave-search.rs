//! ponytail: port dari 9router `open-sse/providers/registry/brave-search.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "brave-search";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "brave-search",
    fields: &[("id", Value::Str("brave-search")), ("alias", Value::Str("brave")), ("display", Value::Obj(&[("name", Value::Str("Brave Search")), ("icon", Value::Str("travel_explore")), ("color", Value::Str("#FB542B")), ("textIcon", Value::Str("BR")), ("website", Value::Str("https://brave.com/search/api")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://api-dashboard.search.brave.com/app/keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.search.brave.com/res/v1")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-subscription-token")), ("costPerQuery", Value::Float(0.005)), ("freeMonthlyQuota", Value::Float(1000.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(20.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
