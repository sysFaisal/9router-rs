//! ponytail: port dari 9router `open-sse/providers/registry/fireworks.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "fireworks";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "fireworks",
    fields: &[("id", Value::Str("fireworks")), ("priority", Value::Float(50.0)), ("alias", Value::Str("fireworks")), ("display", Value::Obj(&[("name", Value::Str("Fireworks AI")), ("icon", Value::Str("local_fire_department")), ("color", Value::Str("#7B2EF2")), ("textIcon", Value::Str("FW")), ("website", Value::Str("https://fireworks.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://fireworks.ai/account/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.fireworks.ai/inference/v1/chat/completions")), ("validateUrl", Value::Str("https://api.fireworks.ai/inference/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("accounts/fireworks/models/deepseek-v3p1")), ("name", Value::Str("DeepSeek V3.1"))]), Value::Obj(&[("id", Value::Str("accounts/fireworks/models/llama-v3p3-70b-instruct")), ("name", Value::Str("Llama 3.3 70B"))]), Value::Obj(&[("id", Value::Str("accounts/fireworks/models/qwen3-235b-a22b")), ("name", Value::Str("Qwen3 235B"))]), Value::Obj(&[("id", Value::Str("nomic-ai/nomic-embed-text-v1.5")), ("name", Value::Str("Nomic Embed Text v1.5")), ("kind", Value::Str("embedding"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.fireworks.ai/inference/v1/embeddings"))]))],
};
