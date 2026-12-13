//! ponytail: port dari 9router `open-sse/providers/registry/cohere.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "cohere";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "cohere",
    fields: &[("id", Value::Str("cohere")), ("priority", Value::Float(90.0)), ("alias", Value::Str("cohere")), ("display", Value::Obj(&[("name", Value::Str("Cohere")), ("icon", Value::Str("hub")), ("color", Value::Str("#39594D")), ("textIcon", Value::Str("CO")), ("website", Value::Str("https://cohere.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://dashboard.cohere.com/api-keys"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.cohere.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.cohere.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("command-r-plus-08-2024")), ("name", Value::Str("Command R+ (Aug 2024)"))]), Value::Obj(&[("id", Value::Str("command-r-08-2024")), ("name", Value::Str("Command R (Aug 2024)"))]), Value::Obj(&[("id", Value::Str("command-a-03-2025")), ("name", Value::Str("Command A (Mar 2025)"))])]))],
};
