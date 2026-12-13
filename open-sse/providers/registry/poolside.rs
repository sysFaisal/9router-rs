//! ponytail: port dari 9router `open-sse/providers/registry/poolside.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "poolside";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "poolside",
    fields: &[("id", Value::Str("poolside")), ("priority", Value::Float(60.0)), ("alias", Value::Str("poolside")), ("aliases", Value::Arr(&[Value::Str("ps")])), ("uiAlias", Value::Str("ps")), ("display", Value::Obj(&[("name", Value::Str("Poolside")), ("icon", Value::Str("water_drop")), ("color", Value::Str("#0EA5E9")), ("textIcon", Value::Str("PS")), ("website", Value::Str("https://poolside.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://platform.poolside.ai/api-keys"))]))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://inference.poolside.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://inference.poolside.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("poolside/laguna-s-2.1")), ("name", Value::Str("Laguna S 2.1"))]), Value::Obj(&[("id", Value::Str("poolside/laguna-xs-2.1")), ("name", Value::Str("Laguna XS 2.1"))])]))],
};
