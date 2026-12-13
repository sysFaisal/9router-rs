//! ponytail: port dari 9router `open-sse/providers/registry/mmf.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "mmf";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "mmf",
    fields: &[("id", Value::Str("mmf")), ("hidden", Value::Bool(true)), ("priority", Value::Float(200.0)), ("display", Value::Obj(&[("name", Value::Str("MMF")), ("icon", Value::Str("hub")), ("color", Value::Str("#6366F1")), ("textIcon", Value::Str("MF"))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.xiaomimimo.com/api/free-ai/openai/chat")), ("noAuth", Value::Bool(true))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("mimo-auto")), ("name", Value::Str("MiMo Auto"))])]))],
};
