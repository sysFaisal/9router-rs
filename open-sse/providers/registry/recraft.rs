//! ponytail: port dari 9router `open-sse/providers/registry/recraft.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "recraft";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "recraft",
    fields: &[("id", Value::Str("recraft")), ("priority", Value::Float(70.0)), ("alias", Value::Str("recraft")), ("display", Value::Obj(&[("name", Value::Str("Recraft")), ("icon", Value::Str("image")), ("color", Value::Str("#EC4899")), ("textIcon", Value::Str("RC")), ("website", Value::Str("https://recraft.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.recraft.ai/profile/api"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Null), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("recraftv3")), ("name", Value::Str("Recraft V3")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size"), Value::Str("style")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("recraftv2")), ("name", Value::Str("Recraft V2")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size"), Value::Str("style")])), ("kind", Value::Str("image"))])])), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("imageConfig", Value::Obj(&[("baseUrl", Value::Str("https://external.api.recraft.ai/v1/images/generations"))]))],
};
