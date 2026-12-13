//! ponytail: port dari 9router `open-sse/providers/registry/hyperbolic.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "hyperbolic";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "hyperbolic",
    fields: &[("id", Value::Str("hyperbolic")), ("priority", Value::Float(160.0)), ("alias", Value::Str("hyperbolic")), ("aliases", Value::Arr(&[Value::Str("hyp")])), ("uiAlias", Value::Str("hyp")), ("display", Value::Obj(&[("name", Value::Str("Hyperbolic")), ("icon", Value::Str("bolt")), ("color", Value::Str("#00D4FF")), ("textIcon", Value::Str("HY")), ("website", Value::Str("https://hyperbolic.xyz")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://app.hyperbolic.xyz/settings"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.hyperbolic.xyz/v1/chat/completions")), ("validateUrl", Value::Str("https://api.hyperbolic.xyz/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("Qwen/QwQ-32B")), ("name", Value::Str("QwQ 32B"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-R1")), ("name", Value::Str("DeepSeek R1"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V3")), ("name", Value::Str("DeepSeek V3"))]), Value::Obj(&[("id", Value::Str("meta-llama/Llama-3.3-70B-Instruct")), ("name", Value::Str("Llama 3.3 70B"))]), Value::Obj(&[("id", Value::Str("meta-llama/Llama-3.2-3B-Instruct")), ("name", Value::Str("Llama 3.2 3B"))]), Value::Obj(&[("id", Value::Str("Qwen/Qwen2.5-72B-Instruct")), ("name", Value::Str("Qwen 2.5 72B"))]), Value::Obj(&[("id", Value::Str("Qwen/Qwen2.5-Coder-32B-Instruct")), ("name", Value::Str("Qwen 2.5 Coder 32B"))]), Value::Obj(&[("id", Value::Str("NousResearch/Hermes-3-Llama-3.1-70B")), ("name", Value::Str("Hermes 3 70B"))])]))],
};
