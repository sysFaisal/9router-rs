//! ponytail: port dari 9router `open-sse/providers/registry/runcrate.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "runcrate";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "runcrate",
    fields: &[("id", Value::Str("runcrate")), ("priority", Value::Float(65.0)), ("alias", Value::Str("runcrate")), ("aliases", Value::Arr(&[Value::Str("rc")])), ("uiAlias", Value::Str("rc")), ("display", Value::Obj(&[("name", Value::Str("Runcrate")), ("icon", Value::Str("terminal")), ("color", Value::Str("#1A2B79")), ("textIcon", Value::Str("RC")), ("website", Value::Str("https://www.runcrate.ai/inference/free?utm_source=9router&utm_medium=directory&utm_campaign=gpu_pricing")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.runcrate.ai/dashboard/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.runcrate.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://www.runcrate.ai/api/v1/billing/balance"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V4.1-Flash")), ("name", Value::Str("DeepSeek V4.1 Flash"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V4.1-Flash-1017")), ("name", Value::Str("DeepSeek V4.1 Flash 1017"))]), Value::Obj(&[("id", Value::Str("zai-org/GLM-5.3")), ("name", Value::Str("GLM 5.3"))]), Value::Obj(&[("id", Value::Str("zai-org/GLM-5.3-Flash")), ("name", Value::Str("GLM 5.3 Flash"))]), Value::Obj(&[("id", Value::Str("Qwen/Qwen3.8-Flash")), ("name", Value::Str("Qwen3.8 Flash"))]), Value::Obj(&[("id", Value::Str("openai/gpt-oss-120b")), ("name", Value::Str("gpt-oss 120B"))])]))],
};
