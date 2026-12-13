//! ponytail: port dari 9router `open-sse/providers/registry/llm7.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "llm7";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "llm7",
    fields: &[("id", Value::Str("llm7")), ("alias", Value::Str("llm7")), ("aliases", Value::Arr(&[Value::Str("llm-7")])), ("uiAlias", Value::Str("llm7")), ("display", Value::Obj(&[("name", Value::Str("LLM7")), ("icon", Value::Str("pool")), ("color", Value::Str("#7C3AED")), ("textIcon", Value::Str("L7")), ("website", Value::Str("https://llm7.io")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://llm7.io"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.llm7.io/v1/chat/completions")), ("validateUrl", Value::Str("https://api.llm7.io/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("gpt-5.5")), ("name", Value::Str("GPT-5.5 (LLM7)")), ("contextLength", Value::Float(1050000.0))]), Value::Obj(&[("id", Value::Str("claude-opus-5")), ("name", Value::Str("Claude Opus 5 (LLM7)")), ("contextLength", Value::Float(1000000.0))]), Value::Obj(&[("id", Value::Str("deepseek-v4-flash")), ("name", Value::Str("DeepSeek V4 Flash (LLM7)")), ("contextLength", Value::Float(1000000.0))]), Value::Obj(&[("id", Value::Str("grok-4.5")), ("name", Value::Str("Grok 4.5 (LLM7)")), ("contextLength", Value::Float(500000.0))]), Value::Obj(&[("id", Value::Str("kimi-k3")), ("name", Value::Str("Kimi K3 (LLM7)")), ("contextLength", Value::Float(1000000.0))])])), ("passthroughModels", Value::Bool(true))],
};
