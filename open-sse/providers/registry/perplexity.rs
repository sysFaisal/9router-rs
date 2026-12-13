//! ponytail: port dari 9router `open-sse/providers/registry/perplexity.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "perplexity";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "perplexity",
    fields: &[("id", Value::Str("perplexity")), ("priority", Value::Float(180.0)), ("alias", Value::Str("perplexity")), ("aliases", Value::Arr(&[Value::Str("pplx")])), ("uiAlias", Value::Str("pplx")), ("display", Value::Obj(&[("name", Value::Str("Perplexity")), ("icon", Value::Str("search")), ("color", Value::Str("#20808D")), ("textIcon", Value::Str("PP")), ("website", Value::Str("https://www.perplexity.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.perplexity.ai/settings/api"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.perplexity.ai/chat/completions")), ("validateUrl", Value::Str("https://api.perplexity.ai/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("sonar-pro")), ("name", Value::Str("Sonar Pro"))]), Value::Obj(&[("id", Value::Str("sonar")), ("name", Value::Str("Sonar"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("webSearch")])), ("searchViaChat", Value::Obj(&[("defaultModel", Value::Str("sonar")), ("endpoint", Value::Str("https://api.perplexity.ai/chat/completions")), ("pricingUrl", Value::Str("https://docs.perplexity.ai/guides/pricing"))]))],
};
