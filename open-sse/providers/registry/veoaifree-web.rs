//! ponytail: port dari 9router `open-sse/providers/registry/veoaifree-web.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "veoaifree-web";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "veoaifree-web",
    fields: &[("id", Value::Str("veoaifree-web")), ("priority", Value::Float(160.0)), ("alias", Value::Str("veo-free")), ("display", Value::Obj(&[("name", Value::Str("Veo AI Free Web")), ("icon", Value::Str("movie")), ("color", Value::Str("#EA4335")), ("textIcon", Value::Str("VF")), ("website", Value::Str("https://veoaifree.com"))])), ("category", Value::Str("apikey")), ("authType", Value::Str("none")), ("authHint", Value::Str("No credentials needed — veoaifree.com free tier (about 6 requests/hour per IP)")), ("transport", Value::Null), ("serviceKinds", Value::Arr(&[Value::Str("image"), Value::Str("video")])), ("videoConfig", Value::Obj(&[("executorDriven", Value::Bool(true))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("veo")), ("name", Value::Str("VEO 3.1 (Free)")), ("params", Value::Arr(&[Value::Str("seconds"), Value::Str("size")])), ("kind", Value::Str("video"))]), Value::Obj(&[("id", Value::Str("seedance")), ("name", Value::Str("Seedance (Free)")), ("params", Value::Arr(&[Value::Str("seconds"), Value::Str("size")])), ("kind", Value::Str("video"))]), Value::Obj(&[("id", Value::Str("nano-banana")), ("name", Value::Str("Nano Banana (Free)")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))])]))],
};
