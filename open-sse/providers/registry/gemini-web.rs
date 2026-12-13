//! ponytail: port dari 9router `open-sse/providers/registry/gemini-web.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "gemini-web";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "gemini-web",
    fields: &[("id", Value::Str("gemini-web")), ("priority", Value::Float(220.0)), ("alias", Value::Str("gemini-web")), ("aliases", Value::Arr(&[Value::Str("gweb")])), ("uiAlias", Value::Str("gemini-web")), ("display", Value::Obj(&[("name", Value::Str("Gemini Web")), ("icon", Value::Str("auto_awesome")), ("color", Value::Str("#4285F4")), ("textIcon", Value::Str("GW")), ("website", Value::Str("https://gemini.google.com"))])), ("category", Value::Str("webCookie")), ("authType", Value::Str("cookie")), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("authHint", Value::Str("Paste your __Secure-1PSID (and __Secure-1PSIDTS) cookie value(s) from gemini.google.com")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://gemini.google.com/app")), ("format", Value::Str("openai")), ("authType", Value::Str("cookie"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("gemini-3.1-pro")), ("name", Value::Str("Gemini 3.1 Pro"))]), Value::Obj(&[("id", Value::Str("gemini-3.7-flash")), ("name", Value::Str("Gemini 3.7 Flash"))]), Value::Obj(&[("id", Value::Str("gemini-3.1-flash-lite")), ("name", Value::Str("Gemini 3.1 Flash-Lite"))]), Value::Obj(&[("id", Value::Str("gemini-image")), ("name", Value::Str("Gemini Image (web)")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))])]))],
};
