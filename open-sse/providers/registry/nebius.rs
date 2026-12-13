//! ponytail: port dari 9router `open-sse/providers/registry/nebius.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "nebius";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "nebius",
    fields: &[("id", Value::Str("nebius")), ("priority", Value::Float(70.0)), ("alias", Value::Str("nebius")), ("display", Value::Obj(&[("name", Value::Str("Nebius AI")), ("icon", Value::Str("cloud")), ("color", Value::Str("#6C5CE7")), ("textIcon", Value::Str("NB")), ("website", Value::Str("https://nebius.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://studio.nebius.com/settings/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.studio.nebius.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.studio.nebius.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("meta-llama/Llama-3.3-70B-Instruct")), ("name", Value::Str("Llama 3.3 70B Instruct"))]), Value::Obj(&[("id", Value::Str("Qwen/Qwen3-Embedding-8B")), ("name", Value::Str("Qwen3 Embedding 8B")), ("kind", Value::Str("embedding"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.tokenfactory.nebius.com/v1/embeddings"))]))],
};
