//! ponytail: port dari 9router `open-sse/providers/registry/chutes.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "chutes";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "chutes",
    fields: &[("id", Value::Str("chutes")), ("priority", Value::Float(70.0)), ("alias", Value::Str("chutes")), ("aliases", Value::Arr(&[Value::Str("ch")])), ("uiAlias", Value::Str("ch")), ("display", Value::Obj(&[("name", Value::Str("Chutes AI")), ("icon", Value::Str("water_drop")), ("color", Value::Str("#ffffffff")), ("textIcon", Value::Str("CH")), ("website", Value::Str("https://chutes.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://chutes.ai/app/api"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://llm.chutes.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://llm.chutes.ai/v1/models"))]))],
};
