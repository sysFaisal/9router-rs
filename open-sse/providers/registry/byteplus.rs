//! ponytail: port dari 9router `open-sse/providers/registry/byteplus.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "byteplus";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "byteplus",
    fields: &[("id", Value::Str("byteplus")), ("priority", Value::Float(70.0)), ("alias", Value::Str("byteplus")), ("aliases", Value::Arr(&[Value::Str("bpm")])), ("uiAlias", Value::Str("bpm")), ("display", Value::Obj(&[("name", Value::Str("BytePlus ModelArk")), ("icon", Value::Str("cloud")), ("color", Value::Str("#2563EB")), ("textIcon", Value::Str("BP")), ("website", Value::Str("https://console.byteplus.com/ark")), ("notice", Value::Obj(&[("text", Value::Str("Free credits for new accounts. Access to Seed 2.0, Kimi K2 Thinking, GLM 4.7, GPT-OSS-120B models.")), ("apiKeyUrl", Value::Str("https://console.byteplus.com/ark/region:ark+ap-southeast-1/apiKey"))]))])), ("category", Value::Str("freeTier")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://ark.ap-southeast.bytepluses.com/api/coding/v3/chat/completions")), ("headers", Value::Obj(&[]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("seed-2-0-pro-260328")), ("name", Value::Str("Seed 2.0 Pro"))]), Value::Obj(&[("id", Value::Str("seed-2-0-code-preview-260328")), ("name", Value::Str("Seed 2.0 Code Preview"))]), Value::Obj(&[("id", Value::Str("seed-2-0-mini-260215")), ("name", Value::Str("Seed 2.0 Mini"))]), Value::Obj(&[("id", Value::Str("seed-2-0-lite-260228")), ("name", Value::Str("Seed 2.0 Lite"))]), Value::Obj(&[("id", Value::Str("kimi-k2-thinking-251104")), ("name", Value::Str("Kimi K2 Thinking"))]), Value::Obj(&[("id", Value::Str("glm-4-7-251222")), ("name", Value::Str("GLM 4.7"))]), Value::Obj(&[("id", Value::Str("gpt-oss-120b-250805")), ("name", Value::Str("GPT-OSS-120B"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm")]))],
};
