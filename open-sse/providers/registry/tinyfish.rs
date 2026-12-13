//! ponytail: port dari 9router `open-sse/providers/registry/tinyfish.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "tinyfish";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "tinyfish",
    fields: &[("id", Value::Str("tinyfish")), ("alias", Value::Str("tinyfish")), ("display", Value::Obj(&[("name", Value::Str("TinyFish")), ("color", Value::Str("#FF6700")), ("textIcon", Value::Str("TF")), ("website", Value::Str("https://www.tinyfish.ai/")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://agent.tinyfish.ai/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webSearch"), Value::Str("webFetch")])), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.search.tinyfish.ai")), ("validateUrl", Value::Str("https://api.search.tinyfish.ai/usage?limit=1")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.0)), ("searchTypes", Value::Arr(&[Value::Str("web"), Value::Str("news"), Value::Str("research_paper")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(10.0)), ("timeoutMs", Value::Float(10000.0))])), ("fetchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.fetch.tinyfish.ai")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("costPerQuery", Value::Float(0.0)), ("formats", Value::Arr(&[Value::Str("markdown"), Value::Str("html")])), ("maxCharacters", Value::Float(100000.0)), ("timeoutMs", Value::Float(150000.0))]))],
};
