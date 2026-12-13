//! ponytail: port dari 9router `open-sse/providers/registry/topaz.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "topaz";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "topaz",
    fields: &[("id", Value::Str("topaz")), ("alias", Value::Str("topaz")), ("display", Value::Obj(&[("name", Value::Str("Topaz")), ("icon", Value::Str("image")), ("color", Value::Str("#059669")), ("textIcon", Value::Str("TP")), ("website", Value::Str("https://topazlabs.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://topazlabs.com/account"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("image")]))],
};
