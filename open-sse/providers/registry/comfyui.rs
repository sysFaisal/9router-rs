//! ponytail: port dari 9router `open-sse/providers/registry/comfyui.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "comfyui";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "comfyui",
    fields: &[("id", Value::Str("comfyui")), ("priority", Value::Float(120.0)), ("alias", Value::Str("comfyui")), ("display", Value::Obj(&[("name", Value::Str("ComfyUI")), ("icon", Value::Str("account_tree")), ("color", Value::Str("#4CAF50")), ("textIcon", Value::Str("CF")), ("website", Value::Str("https://github.com/comfyanonymous/ComfyUI"))])), ("category", Value::Str("apikey")), ("transport", Value::Null), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("flux-dev")), ("name", Value::Str("FLUX Dev")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("sdxl")), ("name", Value::Str("SDXL")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))])])), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("imageConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:8188"))]))],
};
