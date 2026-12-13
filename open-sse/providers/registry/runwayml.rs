//! ponytail: port dari 9router `open-sse/providers/registry/runwayml.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "runwayml";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "runwayml",
    fields: &[("id", Value::Str("runwayml")), ("priority", Value::Float(80.0)), ("alias", Value::Str("runwayml")), ("aliases", Value::Arr(&[Value::Str("runway")])), ("uiAlias", Value::Str("runway")), ("display", Value::Obj(&[("name", Value::Str("Runway ML")), ("icon", Value::Str("movie")), ("color", Value::Str("#000000")), ("textIcon", Value::Str("RW")), ("website", Value::Str("https://runwayml.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://dev.runwayml.com"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Null), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("gen4_image")), ("name", Value::Str("Gen-4 Image")), ("params", Value::Arr(&[Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("gen4_image_turbo")), ("name", Value::Str("Gen-4 Image Turbo")), ("params", Value::Arr(&[Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("gen4_turbo")), ("name", Value::Str("Gen-4 Turbo")), ("params", Value::Arr(&[])), ("kind", Value::Str("video"))]), Value::Obj(&[("id", Value::Str("gen3a_turbo")), ("name", Value::Str("Gen-3 Alpha Turbo")), ("params", Value::Arr(&[])), ("kind", Value::Str("video"))])])), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("imageConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.dev.runwayml.com/v1"))]))],
};
