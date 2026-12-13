//! ponytail: port dari 9router `open-sse/providers/registry/mistral.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "mistral";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "mistral",
    fields: &[("id", Value::Str("mistral")), ("priority", Value::Float(80.0)), ("alias", Value::Str("mistral")), ("display", Value::Obj(&[("name", Value::Str("Mistral")), ("icon", Value::Str("air")), ("color", Value::Str("#FF7000")), ("textIcon", Value::Str("MI")), ("website", Value::Str("https://mistral.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.mistral.ai/api-keys"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.mistral.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.mistral.ai/v1/models")), ("quirks", Value::Obj(&[("dropClientMetadata", Value::Bool(true))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("mistral-large-latest")), ("name", Value::Str("Mistral Large 3"))]), Value::Obj(&[("id", Value::Str("codestral-latest")), ("name", Value::Str("Codestral"))]), Value::Obj(&[("id", Value::Str("mistral-medium-latest")), ("name", Value::Str("Mistral Medium 3"))]), Value::Obj(&[("id", Value::Str("mistral-embed")), ("name", Value::Str("Mistral Embed")), ("kind", Value::Str("embedding"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("imageToText"), Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.mistral.ai/v1/embeddings")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer"))]))],
};
