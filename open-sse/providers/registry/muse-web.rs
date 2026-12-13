//! ponytail: port dari 9router `open-sse/providers/registry/muse-web.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "muse-web";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "muse-web",
    fields: &[("id", Value::Str("muse-web")), ("priority", Value::Float(220.0)), ("alias", Value::Str("muse-web")), ("aliases", Value::Arr(&[Value::Str("mu")])), ("uiAlias", Value::Str("muse-web")), ("display", Value::Obj(&[("name", Value::Str("Muse Web")), ("icon", Value::Str("auto_awesome")), ("color", Value::Str("#7C3AED")), ("textIcon", Value::Str("MU")), ("website", Value::Str("https://muse.ai"))])), ("category", Value::Str("webCookie")), ("authType", Value::Str("cookie")), ("serviceKinds", Value::Arr(&[Value::Str("image"), Value::Str("video")])), ("videoConfig", Value::Obj(&[("executorDriven", Value::Bool(true))])), ("authHint", Value::Str("Paste your muse.ai cookies (hatch_sess=...; hatch_gw=...; hatch_vml=...; hatch_native_auth_device=...) from a logged-in muse.ai session")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://muse.ai")), ("format", Value::Str("openai")), ("authType", Value::Str("cookie"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("muse-chat")), ("name", Value::Str("Muse Chat"))]), Value::Obj(&[("id", Value::Str("muse-image")), ("name", Value::Str("Muse Image")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("muse-video")), ("name", Value::Str("Muse Video")), ("params", Value::Arr(&[Value::Str("size"), Value::Str("seconds"), Value::Str("image")])), ("kind", Value::Str("video"))])]))],
};
