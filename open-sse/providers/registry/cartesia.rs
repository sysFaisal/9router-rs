//! ponytail: port dari 9router `open-sse/providers/registry/cartesia.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "cartesia";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "cartesia",
    fields: &[("id", Value::Str("cartesia")), ("alias", Value::Str("cartesia")), ("display", Value::Obj(&[("name", Value::Str("Cartesia")), ("icon", Value::Str("spatial_audio")), ("color", Value::Str("#FF4F8B")), ("textIcon", Value::Str("CA")), ("website", Value::Str("https://cartesia.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://play.cartesia.ai/keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.cartesia.ai/tts/bytes")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("x-api-key")), ("format", Value::Str("cartesia")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("sonic-2")), ("name", Value::Str("Sonic 2"))]), Value::Obj(&[("id", Value::Str("sonic-3")), ("name", Value::Str("Sonic 3"))])]))])), ("hidden", Value::Bool(true))],
};
