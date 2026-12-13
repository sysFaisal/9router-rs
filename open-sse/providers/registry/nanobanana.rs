//! ponytail: port dari 9router `open-sse/providers/registry/nanobanana.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "nanobanana";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "nanobanana",
    fields: &[("id", Value::Str("nanobanana")), ("priority", Value::Float(80.0)), ("hasFree", Value::Bool(true)), ("alias", Value::Str("nanobanana")), ("aliases", Value::Arr(&[Value::Str("nb")])), ("uiAlias", Value::Str("nb")), ("display", Value::Obj(&[("name", Value::Str("NanoBanana API")), ("icon", Value::Str("extension")), ("color", Value::Str("#FFD700")), ("textIcon", Value::Str("🍌")), ("website", Value::Str("https://nanobananaapi.ai")), ("notice", Value::Obj(&[("text", Value::Str("3rd-party proxy for Google Nano Banana (Gemini 2.5/3 Flash Image). For official, use Gemini provider.")), ("apiKeyUrl", Value::Str("https://nanobananaapi.ai/dashboard"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.nanobananaapi.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.nanobananaapi.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("nanobanana-flash")), ("name", Value::Str("NanoBanana Flash")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("nanobanana-pro")), ("name", Value::Str("NanoBanana Pro")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))])])), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("imageConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.nanobananaapi.ai/api/v1/nanobanana/generate")), ("pollUrl", Value::Str("https://api.nanobananaapi.ai/api/v1/nanobanana/record-info"))]))],
};
