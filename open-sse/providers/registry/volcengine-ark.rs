//! ponytail: port dari 9router `open-sse/providers/registry/volcengine-ark.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "volcengine-ark";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "volcengine-ark",
    fields: &[("id", Value::Str("volcengine-ark")), ("priority", Value::Float(270.0)), ("alias", Value::Str("volcengine-ark")), ("aliases", Value::Arr(&[Value::Str("ark")])), ("uiAlias", Value::Str("ark")), ("display", Value::Obj(&[("name", Value::Str("Volcengine Ark")), ("icon", Value::Str("cloud")), ("color", Value::Str("#1677FF")), ("textIcon", Value::Str("ARK")), ("website", Value::Str("https://ark.cn-beijing.volces.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions")), ("headers", Value::Obj(&[]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("Doubao-Seed-2.0-Code")), ("name", Value::Str("Doubao-Seed-2.0-Code"))]), Value::Obj(&[("id", Value::Str("Doubao-Seed-2.0-pro")), ("name", Value::Str("Doubao-Seed-2.0-pro"))]), Value::Obj(&[("id", Value::Str("Doubao-Seed-2.0-lite")), ("name", Value::Str("Doubao-Seed-2.0-lite"))]), Value::Obj(&[("id", Value::Str("Doubao-Seed-Code")), ("name", Value::Str("Doubao-Seed-Code"))]), Value::Obj(&[("id", Value::Str("DeepSeek-V4-Flash")), ("name", Value::Str("DeepSeek-V4-Flash"))]), Value::Obj(&[("id", Value::Str("DeepSeek-V4-Pro")), ("name", Value::Str("DeepSeek-V4-Pro"))]), Value::Obj(&[("id", Value::Str("GLM-5.1")), ("name", Value::Str("GLM-5.1"))]), Value::Obj(&[("id", Value::Str("MiniMax-M2.7")), ("name", Value::Str("MiniMax-M2.7"))]), Value::Obj(&[("id", Value::Str("Kimi-K2.6")), ("name", Value::Str("Kimi-K2.6"))])]))],
};
