//! ponytail: port dari 9router `open-sse/providers/registry/edge-tts.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "edge-tts";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "edge-tts",
    fields: &[("id", Value::Str("edge-tts")), ("alias", Value::Str("edge-tts")), ("display", Value::Obj(&[("name", Value::Str("Edge TTS")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#0078D4")), ("textIcon", Value::Str("ET"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("mediaPriority", Value::Float(5.0)), ("noAuth", Value::Bool(true)), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("edge-tts")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("format", Value::Str("edge-tts")), ("models", Value::Arr(&[]))]))],
};
