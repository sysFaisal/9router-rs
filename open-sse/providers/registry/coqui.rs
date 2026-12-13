//! ponytail: port dari 9router `open-sse/providers/registry/coqui.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "coqui";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "coqui",
    fields: &[("id", Value::Str("coqui")), ("alias", Value::Str("coqui")), ("display", Value::Obj(&[("name", Value::Str("Coqui TTS")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#10B981")), ("textIcon", Value::Str("CQ")), ("website", Value::Str("https://github.com/coqui-ai/TTS"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("noAuth", Value::Bool(true)), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:5002/api/tts")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("format", Value::Str("coqui")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("tts_models/en/ljspeech/tacotron2-DDC")), ("name", Value::Str("Tacotron2 DDC (LJSpeech)"))])]))])), ("hidden", Value::Bool(true))],
};
