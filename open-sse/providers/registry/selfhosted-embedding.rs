//! ponytail: port dari 9router `open-sse/providers/registry/selfhosted-embedding.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "selfhosted-embedding";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "selfhosted-embedding",
    fields: &[("id", Value::Str("selfhosted-embedding")), ("priority", Value::Float(50.0)), ("hasFree", Value::Bool(true)), ("alias", Value::Str("selfhosted-embedding")), ("display", Value::Obj(&[("name", Value::Str("Self-hosted Embedding")), ("icon", Value::Str("cloud")), ("color", Value::Str("#ffffffff")), ("textIcon", Value::Str("SE")), ("website", Value::Str("https://github.com/ggml-org/llama.cpp"))])), ("category", Value::Str("apikey")), ("auth", Value::Obj(&[("apiKey", Value::Obj(&[("text", Value::Str("Set providerSpecificData.baseUrl to the OpenAI base URL, e.g. http://host:8080/v1 — /embeddings is appended. The API key is not checked by local servers; any value works."))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("embedding")), ("name", Value::Str("Self-hosted embedding model")), ("kind", Value::Str("embedding"))])])), ("serviceKinds", Value::Arr(&[Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("http://localhost:8080/v1/embeddings")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("bearer"))]))],
};
