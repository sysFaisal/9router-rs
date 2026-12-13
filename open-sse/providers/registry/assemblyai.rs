//! ponytail: port dari 9router `open-sse/providers/registry/assemblyai.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "assemblyai";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "assemblyai",
    fields: &[("id", Value::Str("assemblyai")), ("priority", Value::Float(30.0)), ("alias", Value::Str("assemblyai")), ("aliases", Value::Arr(&[Value::Str("aai")])), ("uiAlias", Value::Str("aai")), ("display", Value::Obj(&[("name", Value::Str("AssemblyAI")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#0062FF")), ("textIcon", Value::Str("AA")), ("website", Value::Str("https://assemblyai.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.assemblyai.com/app/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.assemblyai.com/v1/audio/transcriptions")), ("validateUrl", Value::Str("https://api.assemblyai.com/v1/account"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("universal-3-pro")), ("name", Value::Str("Universal 3 Pro")), ("params", Value::Arr(&[Value::Str("language")])), ("kind", Value::Str("stt"))]), Value::Obj(&[("id", Value::Str("universal-2")), ("name", Value::Str("Universal 2")), ("params", Value::Arr(&[Value::Str("language")])), ("kind", Value::Str("stt"))]), Value::Obj(&[("id", Value::Str("best")), ("name", Value::Str("Best (Nano + Universal)")), ("kind", Value::Str("stt"))]), Value::Obj(&[("id", Value::Str("nano")), ("name", Value::Str("Nano (Fast)")), ("kind", Value::Str("stt"))])])), ("serviceKinds", Value::Arr(&[Value::Str("stt")])), ("sttConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.assemblyai.com/v2/transcript")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("authorization")), ("format", Value::Str("assemblyai"))]))],
};
