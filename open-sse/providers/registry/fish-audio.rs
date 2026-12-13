//! ponytail: port dari 9router `open-sse/providers/registry/fish-audio.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "fish-audio";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "fish-audio",
    fields: &[("id", Value::Str("fish-audio")), ("alias", Value::Str("fish")), ("display", Value::Obj(&[("name", Value::Str("Fish Audio")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#1E9BF0")), ("textIcon", Value::Str("FA")), ("website", Value::Str("https://fish.audio")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://fish.audio/app/api-keys/"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.fish.audio/v1/tts")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("format", Value::Str("fish-audio")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("s2.1-pro-free")), ("name", Value::Str("S2.1 Pro Free"))]), Value::Obj(&[("id", Value::Str("s2.1-pro")), ("name", Value::Str("S2.1 Pro"))]), Value::Obj(&[("id", Value::Str("s2-pro")), ("name", Value::Str("S2 Pro"))]), Value::Obj(&[("id", Value::Str("s1")), ("name", Value::Str("S1"))])]))]))],
};
