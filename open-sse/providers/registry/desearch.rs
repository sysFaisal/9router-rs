//! ponytail: port dari 9router `open-sse/providers/registry/desearch.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "desearch";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "desearch",
    fields: &[("id", Value::Str("desearch")), ("alias", Value::Str("desearch")), ("display", Value::Obj(&[("name", Value::Str("Desearch")), ("icon", Value::Str("search")), ("color", Value::Str("#1E4094")), ("textIcon", Value::Str("DS")), ("website", Value::Str("https://desearch.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.desearch.ai/"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.desearch.ai/web")), ("validateUrl", Value::Str("https://api.desearch.ai/desearch/balance")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("authorization")), ("searchTypes", Value::Arr(&[Value::Str("web")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(20.0)), ("maxRedirects", Value::Float(0.0)), ("timeoutMs", Value::Float(10000.0))]))],
};
