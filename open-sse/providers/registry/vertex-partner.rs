//! ponytail: port dari 9router `open-sse/providers/registry/vertex-partner.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "vertex-partner";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "vertex-partner",
    fields: &[("id", Value::Str("vertex-partner")), ("priority", Value::Float(260.0)), ("alias", Value::Str("vertex-partner")), ("aliases", Value::Arr(&[Value::Str("vxp")])), ("uiAlias", Value::Str("vxp")), ("display", Value::Obj(&[("name", Value::Str("Vertex Partner")), ("icon", Value::Str("cloud")), ("color", Value::Str("#34A853")), ("textIcon", Value::Str("VP")), ("website", Value::Str("https://cloud.google.com/vertex-ai/generative-ai/docs/partner-models/use-partner-models")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.cloud.google.com/iam-admin/serviceaccounts"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://aiplatform.googleapis.com"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("deepseek-ai/deepseek-v3.2-maas")), ("name", Value::Str("DeepSeek V3.2 (Vertex)"))]), Value::Obj(&[("id", Value::Str("qwen/qwen3-next-80b-a3b-thinking-maas")), ("name", Value::Str("Qwen3 Next 80B Thinking (Vertex)"))]), Value::Obj(&[("id", Value::Str("qwen/qwen3-next-80b-a3b-instruct-maas")), ("name", Value::Str("Qwen3 Next 80B Instruct (Vertex)"))]), Value::Obj(&[("id", Value::Str("zai-org/glm-5-maas")), ("name", Value::Str("GLM-5 (Vertex)"))])]))],
};
