//! ponytail: port dari 9router `open-sse/providers/registry/sambanova.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "sambanova";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "sambanova",
    fields: &[("id", Value::Str("sambanova")), ("alias", Value::Str("samba")), ("aliases", Value::Arr(&[Value::Str("sambanova-ai")])), ("uiAlias", Value::Str("samba")), ("hidden", Value::Bool(true)), ("display", Value::Obj(&[("name", Value::Str("SambaNova")), ("icon", Value::Str("memory")), ("color", Value::Str("#F97316")), ("textIcon", Value::Str("SN")), ("website", Value::Str("https://sambanova.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://cloud.sambanova.ai/apis"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.sambanova.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.sambanova.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("MiniMax-M2.7")), ("name", Value::Str("MiniMax M2.7")), ("contextLength", Value::Float(196608.0))])]))],
};
