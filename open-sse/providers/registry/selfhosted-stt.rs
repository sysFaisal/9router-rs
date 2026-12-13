//! ponytail: port dari 9router `open-sse/providers/registry/selfhosted-stt.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "selfhosted-stt";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "selfhosted-stt",
    fields: &[("id", Value::Str("selfhosted-stt")), ("priority", Value::Float(50.0)), ("hasFree", Value::Bool(true)), ("alias", Value::Str("selfhosted-stt")), ("display", Value::Obj(&[("name", Value::Str("Self-hosted STT")), ("icon", Value::Str("cloud")), ("color", Value::Str("#ffffffff")), ("textIcon", Value::Str("ST")), ("website", Value::Str("https://github.com/ggml-org/whisper.cpp"))])), ("category", Value::Str("apikey")), ("auth", Value::Obj(&[("apiKey", Value::Obj(&[("text", Value::Str("Set providerSpecificData.baseUrl to the full transcriptions URL, e.g. http://host:8080/v1/audio/transcriptions. The API key is not checked by local servers; any value works."))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("whisper-1")), ("name", Value::Str("Whisper (self-hosted)")), ("params", Value::Arr(&[Value::Str("language"), Value::Str("response_format"), Value::Str("temperature"), Value::Str("prompt")])), ("kind", Value::Str("stt"))])])), ("serviceKinds", Value::Arr(&[Value::Str("stt")])), ("sttConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:8080/v1/audio/transcriptions")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("format", Value::Str("openai"))]))],
};
