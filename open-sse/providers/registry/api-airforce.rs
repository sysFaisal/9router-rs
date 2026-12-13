//! ponytail: port dari 9router `open-sse/providers/registry/api-airforce.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "api-airforce";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "api-airforce",
    fields: &[("id", Value::Str("api-airforce")), ("alias", Value::Str("af")), ("aliases", Value::Arr(&[Value::Str("airforce")])), ("uiAlias", Value::Str("af")), ("display", Value::Obj(&[("name", Value::Str("API.airforce")), ("icon", Value::Str("flight")), ("color", Value::Str("#0EA5E9")), ("textIcon", Value::Str("AF")), ("website", Value::Str("https://api.airforce")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://api.airforce"))]))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("passthroughModels", Value::Bool(true)), ("modelsFetcher", Value::Obj(&[("url", Value::Str("https://api.airforce/v1/models")), ("type", Value::Str("airforce-free"))])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.airforce/v1/chat/completions")), ("validateUrl", Value::Str("https://api.airforce/v1/models")), ("headers", Value::Obj(&[("HTTP-Referer", Value::Str("https://endpoint-proxy.local")), ("X-Title", Value::Str("Endpoint Proxy"))])), ("forceStream", Value::Bool(true))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("gpt-oss-120b")), ("name", Value::Str("GPT-OSS 120B (Free)")), ("contextLength", Value::Float(131072.0))]), Value::Obj(&[("id", Value::Str("gpt-oss-20b")), ("name", Value::Str("GPT-OSS 20B (Free)")), ("contextLength", Value::Float(131072.0))]), Value::Obj(&[("id", Value::Str("kimi-k2.7-code")), ("name", Value::Str("Kimi K2.7 Code (Free)")), ("contextLength", Value::Float(262144.0))])]))],
};
