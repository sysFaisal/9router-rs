//! ponytail: port dari 9router `open-sse/providers/registry/v1m.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "v1m";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "v1m",
    fields: &[("id", Value::Str("v1m")), ("priority", Value::Float(45.0)), ("alias", Value::Str("v1m")), ("aliases", Value::Arr(&[Value::Str("systemone"), Value::Str("jev")])), ("uiAlias", Value::Str("v1m")), ("display", Value::Obj(&[("name", Value::Str("v1m (System One)")), ("icon", Value::Str("psychology")), ("color", Value::Str("#6366F1")), ("textIcon", Value::Str("V1")), ("website", Value::Str("https://v1m.ir")), ("notice", Value::Obj(&[("text", Value::Str("v1m System One calibrated decision engine. Fast probabilistic evaluations over state and questions.")), ("apiKeyUrl", Value::Str("https://v1m.ir"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("hasProviderSpecificData", Value::Bool(true)), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("rev-latest")), ("name", Value::Str("v1m Rev Latest (Calibrated)")), ("kind", Value::Str("systemone"))]), Value::Obj(&[("id", Value::Str("v1m-decision-engine")), ("name", Value::Str("v1m Decision Engine")), ("kind", Value::Str("systemone"))])])), ("serviceKinds", Value::Arr(&[Value::Str("systemone")])), ("systemoneConfig", Value::Obj(&[("baseUrl", Value::Str("https://v1m.ir/v1/systemone")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer"))]))],
};
