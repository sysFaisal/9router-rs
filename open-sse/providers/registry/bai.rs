//! ponytail: port dari 9router `open-sse/providers/registry/bai.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "bai";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "bai",
    fields: &[("id", Value::Str("bai")), ("priority", Value::Float(120.0)), ("alias", Value::Str("bai")), ("aliases", Value::Arr(&[Value::Str("b-ai")])), ("uiAlias", Value::Str("bai")), ("display", Value::Obj(&[("name", Value::Str("B.AI")), ("icon", Value::Str("account_balance")), ("color", Value::Str("#0369A1")), ("textIcon", Value::Str("BA")), ("website", Value::Str("https://b.ai")), ("notice", Value::Obj(&[("text", Value::Str("OpenAI-compatible gateway with one of the larger catalogues here. Accepts a bearer token or an x-api-key header. Model ids are fetched live from the provider.")), ("apiKeyUrl", Value::Str("https://b.ai"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.b.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.b.ai/v1/models"))])), ("modelsFetcher", Value::Obj(&[("url", Value::Str("https://api.b.ai/v1/models")), ("type", Value::Str("openai"))])), ("passthroughModels", Value::Bool(true))],
};
