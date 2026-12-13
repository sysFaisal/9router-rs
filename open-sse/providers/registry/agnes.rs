//! ponytail: port dari 9router `open-sse/providers/registry/agnes.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "agnes";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "agnes",
    fields: &[("id", Value::Str("agnes")), ("priority", Value::Float(120.0)), ("alias", Value::Str("agnes")), ("aliases", Value::Arr(&[Value::Str("agnes-ai")])), ("uiAlias", Value::Str("agnes")), ("display", Value::Obj(&[("name", Value::Str("Agnes AI")), ("icon", Value::Str("auto_awesome")), ("color", Value::Str("#7C3AED")), ("textIcon", Value::Str("AG")), ("website", Value::Str("https://agnes-ai.com")), ("notice", Value::Obj(&[("text", Value::Str("OpenAI-compatible gateway from Agnes AI, offering free API credits on sign-up. Accepts a bearer token or an x-api-key header.")), ("apiKeyUrl", Value::Str("https://platform.agnes-ai.com"))]))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://apihub.agnes-ai.com/v1/chat/completions")), ("validateUrl", Value::Str("https://apihub.agnes-ai.com/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("agnes-2.5-flash")), ("name", Value::Str("Agnes 2.5 Flash"))]), Value::Obj(&[("id", Value::Str("agnes-2.5-pro")), ("name", Value::Str("Agnes 2.5 Pro"))]), Value::Obj(&[("id", Value::Str("agnes-2.5-pro-beta")), ("name", Value::Str("Agnes 2.5 Pro Beta"))]), Value::Obj(&[("id", Value::Str("agnes-3.0-flash")), ("name", Value::Str("Agnes 3.0 Flash"))])])), ("passthroughModels", Value::Bool(true))],
};
