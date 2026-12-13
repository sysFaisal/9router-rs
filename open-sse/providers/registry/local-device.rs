//! ponytail: port dari 9router `open-sse/providers/registry/local-device.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "local-device";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "local-device",
    fields: &[("id", Value::Str("local-device")), ("alias", Value::Str("local-device")), ("display", Value::Obj(&[("name", Value::Str("Local Device")), ("icon", Value::Str("speaker")), ("color", Value::Str("#64748B")), ("textIcon", Value::Str("LD"))])), ("category", Value::Str("freeTier")), ("authType", Value::Str("none")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("mediaPriority", Value::Float(5.0)), ("noAuth", Value::Bool(true)), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("local-device")), ("authType", Value::Str("none")), ("authHeader", Value::Str("none")), ("format", Value::Str("local-device")), ("models", Value::Arr(&[]))]))],
};
