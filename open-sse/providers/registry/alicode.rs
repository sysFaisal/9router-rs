//! ponytail: port dari 9router `open-sse/providers/registry/alicode.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "alicode";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "alicode",
    fields: &[("id", Value::Str("alicode")), ("priority", Value::Float(20.0)), ("alias", Value::Str("alicode")), ("display", Value::Obj(&[("name", Value::Str("Alibaba")), ("icon", Value::Str("cloud")), ("color", Value::Str("#FF6A00")), ("textIcon", Value::Str("ALi")), ("website", Value::Str("https://bailian.console.aliyun.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://bailian.console.aliyun.com/?apiKey=1"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://coding.dashscope.aliyuncs.com/v1/chat/completions")), ("headers", Value::Obj(&[])), ("quirks", Value::Obj(&[("preserveCacheControl", Value::Bool(true))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("qwen3.5-plus")), ("name", Value::Str("Qwen3.5 Plus"))]), Value::Obj(&[("id", Value::Str("kimi-k2.5")), ("name", Value::Str("Kimi K2.5"))]), Value::Obj(&[("id", Value::Str("glm-5")), ("name", Value::Str("GLM 5"))]), Value::Obj(&[("id", Value::Str("MiniMax-M2.5")), ("name", Value::Str("MiniMax M2.5"))]), Value::Obj(&[("id", Value::Str("qwen3-max-2026-01-23")), ("name", Value::Str("Qwen3 Max"))]), Value::Obj(&[("id", Value::Str("qwen3-coder-next")), ("name", Value::Str("Qwen3 Coder Next"))]), Value::Obj(&[("id", Value::Str("qwen3-coder-plus")), ("name", Value::Str("Qwen3 Coder Plus"))]), Value::Obj(&[("id", Value::Str("glm-4.7")), ("name", Value::Str("GLM 4.7"))])]))],
};
