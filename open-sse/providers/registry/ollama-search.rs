//! ponytail: port dari 9router `open-sse/providers/registry/ollama-search.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "ollama-search";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "ollama-search",
    fields: &[("id", Value::Str("ollama-search")), ("alias", Value::Str("ollama-search")), ("display", Value::Obj(&[("name", Value::Str("Ollama Search")), ("icon", Value::Str("cloud")), ("color", Value::Str("#ffffff")), ("textIcon", Value::Str("OL")), ("website", Value::Str("https://ollama.com")), ("notice", Value::Obj(&[("text", Value::Str("Web search via Ollama Cloud subscription. Reuses the API key from the Ollama (chat) provider.")), ("apiKeyUrl", Value::Str("https://ollama.com/settings/keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("serviceKinds", Value::Arr(&[Value::Str("webSearch")])), ("credentialFallback", Value::Str("ollama")), ("searchConfig", Value::Obj(&[("baseUrl", Value::Str("https://ollama.com/api/web_search")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.0)), ("freeMonthlyQuota", Value::Float(1000.0)), ("searchTypes", Value::Arr(&[Value::Str("web")])), ("defaultMaxResults", Value::Float(5.0)), ("maxMaxResults", Value::Float(10.0)), ("timeoutMs", Value::Float(10000.0)), ("cacheTTLMs", Value::Float(300000.0))]))],
};
