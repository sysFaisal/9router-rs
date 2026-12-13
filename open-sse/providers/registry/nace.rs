//! ponytail: port dari 9router `open-sse/providers/registry/nace.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "nace";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "nace",
    fields: &[("id", Value::Str("nace")), ("priority", Value::Float(48.0)), ("alias", Value::Str("nace")), ("aliases", Value::Arr(&[Value::Str("drex")])), ("uiAlias", Value::Str("nace")), ("display", Value::Obj(&[("name", Value::Str("Nace Drex")), ("icon", Value::Str("psychology")), ("color", Value::Str("#1D1D16")), ("textIcon", Value::Str("DX")), ("website", Value::Str("https://console.nace.ai")), ("notice", Value::Obj(&[("text", Value::Str("Drex decision models on the System One protocol (noul / choice / score questions, calibrated probabilities). drex-max also accepts a top-level `images` array; drex-v2.0 is text-only. Paste a console.nace.ai API key (sent as a Bearer token).")), ("apiKeyUrl", Value::Str("https://console.nace.ai/dashboard/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("drex-max")), ("name", Value::Str("Drex Max")), ("kind", Value::Str("systemone"))]), Value::Obj(&[("id", Value::Str("drex-v2.0")), ("name", Value::Str("Drex 2.0")), ("kind", Value::Str("systemone"))])])), ("serviceKinds", Value::Arr(&[Value::Str("systemone")])), ("systemoneConfig", Value::Obj(&[("baseUrl", Value::Str("https://console.nace.ai/v1/systemone")), ("path", Value::Str("/v1/systemone")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer"))]))],
};
