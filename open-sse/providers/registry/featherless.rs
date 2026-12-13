//! ponytail: port dari 9router `open-sse/providers/registry/featherless.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "featherless";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "featherless",
    fields: &[("id", Value::Str("featherless")), ("priority", Value::Float(65.0)), ("alias", Value::Str("featherless")), ("aliases", Value::Arr(&[Value::Str("fl")])), ("uiAlias", Value::Str("fl")), ("display", Value::Obj(&[("name", Value::Str("Featherless")), ("icon", Value::Str("flutter_dash")), ("color", Value::Str("#111827")), ("textIcon", Value::Str("FL")), ("website", Value::Str("https://featherless.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://featherless.ai/account/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.featherless.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.featherless.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V4-Pro")), ("name", Value::Str("DeepSeek V4 Pro"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V4-Flash")), ("name", Value::Str("DeepSeek V4 Flash"))]), Value::Obj(&[("id", Value::Str("zai-org/GLM-5.2")), ("name", Value::Str("GLM 5.2"))]), Value::Obj(&[("id", Value::Str("zai-org/GLM-5.1")), ("name", Value::Str("GLM 5.1"))]), Value::Obj(&[("id", Value::Str("moonshotai/Kimi-K2.7-Code")), ("name", Value::Str("Kimi K2.7 Code"))]), Value::Obj(&[("id", Value::Str("moonshotai/Kimi-K2.6")), ("name", Value::Str("Kimi K2.6"))]), Value::Obj(&[("id", Value::Str("moonshotai/Kimi-K2.5")), ("name", Value::Str("Kimi K2.5"))])]))],
};
