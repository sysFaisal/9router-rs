//! ponytail: port dari 9router `open-sse/providers/registry/playht.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "playht";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "playht",
    fields: &[("id", Value::Str("playht")), ("alias", Value::Str("playht")), ("display", Value::Obj(&[("name", Value::Str("PlayHT")), ("icon", Value::Str("play_circle")), ("color", Value::Str("#00B4D8")), ("textIcon", Value::Str("PH")), ("website", Value::Str("https://play.ht")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://play.ht/studio/api-access"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.play.ht/api/v2/tts/stream")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("playht")), ("format", Value::Str("playht")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("PlayDialog")), ("name", Value::Str("PlayDialog"))]), Value::Obj(&[("id", Value::Str("Play3.0-mini")), ("name", Value::Str("Play 3.0 Mini"))])]))])), ("hidden", Value::Bool(true))],
};
