//! ponytail: port dari 9router `open-sse/providers/registry/cerebras.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "cerebras";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "cerebras",
    fields: &[("id", Value::Str("cerebras")), ("priority", Value::Float(60.0)), ("alias", Value::Str("cerebras")), ("display", Value::Obj(&[("name", Value::Str("Cerebras")), ("icon", Value::Str("memory")), ("color", Value::Str("#FF4F00")), ("textIcon", Value::Str("CB")), ("website", Value::Str("https://www.cerebras.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://cloud.cerebras.ai/platform"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.cerebras.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.cerebras.ai/v1/models")), ("quirks", Value::Obj(&[("dropClientMetadata", Value::Bool(true))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("gpt-oss-120b")), ("name", Value::Str("GPT OSS 120B"))]), Value::Obj(&[("id", Value::Str("zai-glm-4.7")), ("name", Value::Str("ZAI GLM 4.7"))]), Value::Obj(&[("id", Value::Str("llama-3.3-70b")), ("name", Value::Str("Llama 3.3 70B"))]), Value::Obj(&[("id", Value::Str("llama-4-scout-17b-16e-instruct")), ("name", Value::Str("Llama 4 Scout"))]), Value::Obj(&[("id", Value::Str("qwen-3-235b-a22b-instruct-2507")), ("name", Value::Str("Qwen3 235B A22B"))]), Value::Obj(&[("id", Value::Str("qwen-3-32b")), ("name", Value::Str("Qwen3 32B"))])]))],
};
