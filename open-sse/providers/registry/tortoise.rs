//! ponytail: port dari 9router `open-sse/providers/registry/tortoise.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "tortoise";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "tortoise",
    fields: &[("id", Value::Str("tortoise")), ("alias", Value::Str("tortoise")), ("display", Value::Obj(&[("name", Value::Str("Tortoise TTS")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#7C3AED")), ("textIcon", Value::Str("TT")), ("website", Value::Str("https://github.com/neonbjb/tortoise-tts"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("noAuth", Value::Bool(true)), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:5000/api/tts")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("format", Value::Str("tortoise")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("tortoise-v2")), ("name", Value::Str("Tortoise v2"))])]))])), ("hidden", Value::Bool(true))],
};
