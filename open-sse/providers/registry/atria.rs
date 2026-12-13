//! ponytail: port dari 9router `open-sse/providers/registry/atria.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "atria";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "atria",
    fields: &[("id", Value::Str("atria")), ("priority", Value::Float(120.0)), ("alias", Value::Str("atria")), ("aliases", Value::Arr(&[Value::Str("atria-asi")])), ("uiAlias", Value::Str("atria")), ("display", Value::Obj(&[("name", Value::Str("Atria Dawn")), ("icon", Value::Str("flare")), ("color", Value::Str("#C2410C")), ("textIcon", Value::Str("AD")), ("website", Value::Str("https://atria-asi.ai")), ("notice", Value::Obj(&[("text", Value::Str("OpenAI-compatible endpoint from Atria Dawn (AtomInnoLab). Currently a research preview offering a single text model, Atria-Dawn-Preview.")), ("apiKeyUrl", Value::Str("https://api.atria-asi.ai/dashboard"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.atria-asi.ai/v1/chat/completions")), ("validateUrl", Value::Str("https://api.atria-asi.ai/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("Atria-Dawn-Preview")), ("name", Value::Str("Atria Dawn Preview"))])])), ("passthroughModels", Value::Bool(true))],
};
