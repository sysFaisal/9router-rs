//! ponytail: port dari 9router `open-sse/providers/registry/selfhosted-tts.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "selfhosted-tts";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "selfhosted-tts",
    fields: &[("id", Value::Str("selfhosted-tts")), ("priority", Value::Float(50.0)), ("hasFree", Value::Bool(true)), ("alias", Value::Str("selfhosted-tts")), ("display", Value::Obj(&[("name", Value::Str("Self-hosted TTS")), ("icon", Value::Str("cloud")), ("color", Value::Str("#ffffffff")), ("textIcon", Value::Str("TT")), ("website", Value::Str("https://github.com/remsky/Kokoro-FastAPI"))])), ("category", Value::Str("apikey")), ("auth", Value::Obj(&[("apiKey", Value::Obj(&[("text", Value::Str("Set providerSpecificData.baseUrl to the server root, e.g. http://host:8080 — /v1/audio/speech is appended. The API key is not checked by local servers; any value works."))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("kokoro")), ("name", Value::Str("Kokoro (self-hosted)")), ("params", Value::Arr(&[Value::Str("voice"), Value::Str("response_format"), Value::Str("speed")])), ("kind", Value::Str("tts"))])])), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:8880")), ("defaultModel", Value::Str("kokoro")), ("authType", Value::Str("apikey")), ("format", Value::Str("openai-speech"))]))],
};
