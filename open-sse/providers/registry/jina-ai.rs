//! ponytail: port dari 9router `open-sse/providers/registry/jina-ai.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "jina-ai";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "jina-ai",
    fields: &[("id", Value::Str("jina-ai")), ("alias", Value::Str("jina")), ("display", Value::Obj(&[("name", Value::Str("Jina AI")), ("icon", Value::Str("blur_on")), ("color", Value::Str("#2563EB")), ("textIcon", Value::Str("JA")), ("website", Value::Str("https://jina.ai")), ("notice", Value::Obj(&[("text", Value::Str("10M free tokens on signup (non-commercial), no credit card required.")), ("apiKeyUrl", Value::Str("https://jina.ai/?sui=apikey"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.jina.ai/v1/embeddings")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("jina-embeddings-v3")), ("name", Value::Str("Jina Embeddings v3")), ("dimensions", Value::Float(1024.0))]), Value::Obj(&[("id", Value::Str("jina-embeddings-v2-base-en")), ("name", Value::Str("Jina Embeddings v2 Base EN")), ("dimensions", Value::Float(768.0))]), Value::Obj(&[("id", Value::Str("jina-embeddings-v2-base-code")), ("name", Value::Str("Jina Embeddings v2 Base Code")), ("dimensions", Value::Float(768.0))])]))]))],
};
