//! ponytail: port dari 9router `open-sse/providers/registry/perplexity-web.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "perplexity-web";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "perplexity-web",
    fields: &[("id", Value::Str("perplexity-web")), ("priority", Value::Float(220.0)), ("alias", Value::Str("perplexity-web")), ("aliases", Value::Arr(&[Value::Str("pw")])), ("uiAlias", Value::Str("pw")), ("display", Value::Obj(&[("name", Value::Str("Perplexity Web (Pro/Max)")), ("icon", Value::Str("search")), ("color", Value::Str("#20808D")), ("textIcon", Value::Str("PW")), ("website", Value::Str("https://www.perplexity.ai"))])), ("category", Value::Str("webCookie")), ("authType", Value::Str("cookie")), ("serviceKinds", Value::Arr(&[])), ("authHint", Value::Str("Paste your __Secure-next-auth.session-token cookie value from perplexity.ai")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://www.perplexity.ai/rest/sse/perplexity_ask")), ("format", Value::Str("perplexity-web")), ("authType", Value::Str("cookie"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("pplx-auto")), ("name", Value::Str("Perplexity Auto (Free)"))]), Value::Obj(&[("id", Value::Str("pplx-sonar")), ("name", Value::Str("Perplexity Sonar"))]), Value::Obj(&[("id", Value::Str("pplx-gpt")), ("name", Value::Str("GPT-5.4 (via Perplexity)"))]), Value::Obj(&[("id", Value::Str("pplx-gemini")), ("name", Value::Str("Gemini 3.1 Pro (via Perplexity)"))]), Value::Obj(&[("id", Value::Str("pplx-sonnet")), ("name", Value::Str("Claude Sonnet 4.6 (via Perplexity)"))]), Value::Obj(&[("id", Value::Str("pplx-opus")), ("name", Value::Str("Claude Opus 4.6 (via Perplexity)"))]), Value::Obj(&[("id", Value::Str("pplx-nemotron")), ("name", Value::Str("Nemotron 3 Super (via Perplexity)"))])]))],
};
