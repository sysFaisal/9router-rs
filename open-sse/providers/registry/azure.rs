//! ponytail: port dari 9router `open-sse/providers/registry/azure.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "azure";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "azure",
    fields: &[("id", Value::Str("azure")), ("priority", Value::Float(40.0)), ("alias", Value::Str("azure")), ("display", Value::Obj(&[("name", Value::Str("Azure OpenAI")), ("icon", Value::Str("cloud")), ("color", Value::Str("#0078D4")), ("textIcon", Value::Str("AZ")), ("website", Value::Str("https://azure.microsoft.com/en-us/products/ai-services/openai-service")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://portal.azure.com/#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub/~/OpenAI"))]))])), ("category", Value::Str("apikey")), ("hasProviderSpecificData", Value::Bool(true)), ("transport", Value::Obj(&[("baseUrl", Value::Str("")), ("headers", Value::Obj(&[]))]))],
};
