//! ponytail: port dari 9router `open-sse/providers/registry/dahl.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "dahl";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "dahl",
    fields: &[("id", Value::Str("dahl")), ("priority", Value::Float(120.0)), ("alias", Value::Str("dahl")), ("aliases", Value::Arr(&[Value::Str("dahl-inference")])), ("uiAlias", Value::Str("dahl")), ("display", Value::Obj(&[("name", Value::Str("Dahl Inference")), ("icon", Value::Str("hub")), ("color", Value::Str("#1E40AF")), ("textIcon", Value::Str("DH")), ("website", Value::Str("https://dahl.global")), ("notice", Value::Obj(&[("text", Value::Str("OpenAI-compatible Gonka inference node. Small, fixed catalogue (GLM-5.3-Flash, DeepSeek-V4-Flash, MiniMax-M2.7) at a flat per-token rate.")), ("apiKeyUrl", Value::Str("https://dahl.global/dashboard"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://inference.dahl.global/v1/chat/completions")), ("validateUrl", Value::Str("https://inference.dahl.global/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("zai-org/GLM-5.3-Flash")), ("name", Value::Str("GLM-5.3 Flash"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-V4-Flash-0731")), ("name", Value::Str("DeepSeek V4 Flash 0731"))]), Value::Obj(&[("id", Value::Str("MiniMaxAI/MiniMax-M2.7")), ("name", Value::Str("MiniMax M2.7"))])])), ("modelsFetcher", Value::Obj(&[("url", Value::Str("https://inference.dahl.global/v1/models")), ("type", Value::Str("openai"))])), ("passthroughModels", Value::Bool(true))],
};
