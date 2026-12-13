//! ponytail: port dari 9router `open-sse/providers/registry/morph.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "morph";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "morph",
    fields: &[("id", Value::Str("morph")), ("alias", Value::Str("morph")), ("aliases", Value::Arr(&[Value::Str("morphllm")])), ("uiAlias", Value::Str("morph")), ("display", Value::Obj(&[("name", Value::Str("Morph")), ("icon", Value::Str("change_history")), ("color", Value::Str("#14B8A6")), ("textIcon", Value::Str("MP")), ("website", Value::Str("https://morphllm.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://morphllm.com"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.morphllm.com/v1/chat/completions")), ("validateUrl", Value::Str("https://api.morphllm.com/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("morph-v3-large")), ("name", Value::Str("Morph v3 Large"))]), Value::Obj(&[("id", Value::Str("morph-v3-fast")), ("name", Value::Str("Morph v3 Fast"))]), Value::Obj(&[("id", Value::Str("morph-qwen35-397b")), ("name", Value::Str("Qwen 3.5 397B (Morph)")), ("contextLength", Value::Float(262144.0))]), Value::Obj(&[("id", Value::Str("morph-minimax27-230b")), ("name", Value::Str("MiniMax M2.7 (Morph)")), ("contextLength", Value::Float(200704.0))]), Value::Obj(&[("id", Value::Str("morph-qwen36-27b")), ("name", Value::Str("Qwen 3.6 27B (Morph)")), ("contextLength", Value::Float(262144.0))]), Value::Obj(&[("id", Value::Str("morph-dsv4flash")), ("name", Value::Str("DeepSeek V4 Flash (Morph)")), ("contextLength", Value::Float(1048576.0))])]))],
};
