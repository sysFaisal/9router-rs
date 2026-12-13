//! ponytail: port dari 9router `open-sse/providers/registry/firecrawl.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "firecrawl";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "firecrawl",
    fields: &[("id", Value::Str("firecrawl")), ("alias", Value::Str("firecrawl")), ("display", Value::Obj(&[("name", Value::Str("Firecrawl")), ("icon", Value::Str("local_fire_department")), ("color", Value::Str("#F59E0B")), ("textIcon", Value::Str("FC")), ("website", Value::Str("https://firecrawl.dev")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://www.firecrawl.dev/app/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("webFetch")])), ("fetchConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.firecrawl.dev/v2/scrape")), ("method", Value::Str("POST")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("costPerQuery", Value::Float(0.002)), ("freeMonthlyQuota", Value::Float(500.0)), ("formats", Value::Arr(&[Value::Str("markdown"), Value::Str("html")])), ("maxCharacters", Value::Float(200000.0)), ("timeoutMs", Value::Float(30000.0))]))],
};
