//! ponytail: port dari 9router `open-sse/providers/registry/inworld.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "inworld";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "inworld",
    fields: &[("id", Value::Str("inworld")), ("alias", Value::Str("inworld")), ("display", Value::Obj(&[("name", Value::Str("Inworld TTS")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#FF6B6B")), ("textIcon", Value::Str("IW")), ("website", Value::Str("https://inworld.ai")), ("notice", Value::Obj(&[("text", Value::Str("Free tier: 40 minutes/month TTS. Paid: TTS-1.5 Mini $0.01/min ($15/1M chars), TTS-1.5 Max $0.025/min ($30/1M chars). 270+ voices, 15 languages.")), ("apiKeyUrl", Value::Str("https://platform.inworld.ai/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.inworld.ai/tts/v1/voice")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("basic")), ("format", Value::Str("inworld")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("inworld-tts-1.5-mini")), ("name", Value::Str("Inworld TTS 1.5 Mini ($0.01/min)"))]), Value::Obj(&[("id", Value::Str("inworld-tts-1.5-max")), ("name", Value::Str("Inworld TTS 1.5 Max ($0.025/min)"))])]))]))],
};
