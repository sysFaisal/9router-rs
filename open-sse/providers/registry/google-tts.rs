//! ponytail: port dari 9router `open-sse/providers/registry/google-tts.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "google-tts";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "google-tts",
    fields: &[("id", Value::Str("google-tts")), ("alias", Value::Str("google-tts")), ("display", Value::Obj(&[("name", Value::Str("Google TTS")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#4285F4")), ("textIcon", Value::Str("GT"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("mediaPriority", Value::Float(5.0)), ("noAuth", Value::Bool(true)), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("google-tts")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("format", Value::Str("google-tts")), ("models", Value::Arr(&[]))]))],
};
