//! ponytail: port dari 9router `open-sse/providers/registry/jina-reader.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "jina-reader";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "jina-reader",
    fields: &[("id", Value::Str("jina-reader")), ("alias", Value::Str("jina-reader")), ("display", Value::Obj(&[("name", Value::Str("Jina Reader")), ("icon", Value::Str("menu_book")), ("color", Value::Str("#000000")), ("textIcon", Value::Str("JR")), ("website", Value::Str("https://jina.ai/reader")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://jina.ai/?sui=apikey"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webFetch")])), ("fetchConfig", Value::Obj(&[("baseUrl", Value::Str("https://r.jina.ai")), ("method", Value::Str("GET")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.0)), ("freeMonthlyQuota", Value::Float(1000000.0)), ("formats", Value::Arr(&[Value::Str("markdown"), Value::Str("text"), Value::Str("html")])), ("maxCharacters", Value::Float(200000.0)), ("timeoutMs", Value::Float(30000.0))]))],
};
