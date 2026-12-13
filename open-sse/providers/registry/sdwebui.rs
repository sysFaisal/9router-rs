//! ponytail: port dari 9router `open-sse/providers/registry/sdwebui.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "sdwebui";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "sdwebui",
    fields: &[("id", Value::Str("sdwebui")), ("priority", Value::Float(110.0)), ("alias", Value::Str("sdwebui")), ("display", Value::Obj(&[("name", Value::Str("SD WebUI")), ("icon", Value::Str("brush")), ("color", Value::Str("#FF7043")), ("textIcon", Value::Str("SD")), ("website", Value::Str("https://github.com/AUTOMATIC1111/stable-diffusion-webui"))])), ("category", Value::Str("apikey")), ("transport", Value::Null), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("stable-diffusion-v1-5")), ("name", Value::Str("Stable Diffusion v1.5")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))]), Value::Obj(&[("id", Value::Str("sdxl-base-1.0")), ("name", Value::Str("SDXL Base 1.0")), ("params", Value::Arr(&[Value::Str("n"), Value::Str("size")])), ("kind", Value::Str("image"))])])), ("serviceKinds", Value::Arr(&[Value::Str("image")])), ("imageConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:7860/sdapi/v1/txt2img"))]))],
};
