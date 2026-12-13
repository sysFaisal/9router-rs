//! ponytail: port dari 9router `open-sse/providers/registry/mimo-free.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "mimo-free";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "mimo-free",
    fields: &[("id", Value::Str("mimo-free")), ("hidden", Value::Bool(true)), ("priority", Value::Float(50.0)), ("hasFree", Value::Bool(true)), ("alias", Value::Str("mmf")), ("uiAlias", Value::Str("mmf")), ("display", Value::Obj(&[("name", Value::Str("MiMo Code Free")), ("icon", Value::Str("smart_toy")), ("color", Value::Str("#FF6900")), ("textIcon", Value::Str("MF"))])), ("category", Value::Str("free")), ("noAuth", Value::Bool(true)), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.xiaomimimo.com/api/free-ai/openai/chat")), ("noAuth", Value::Bool(true))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("mimo-auto")), ("name", Value::Str("MiMo Auto"))])])), ("modelsFetcher", Value::Obj(&[("url", Value::Str("https://models.dev/api.json")), ("type", Value::Str("mimo-free"))])), ("passthroughModels", Value::Bool(true))],
};
