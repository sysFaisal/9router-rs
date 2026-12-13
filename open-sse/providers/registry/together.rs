//! ponytail: port dari 9router `open-sse/providers/registry/together.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "together";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "together",
    fields: &[("id", Value::Str("together")), ("priority", Value::Float(60.0)), ("alias", Value::Str("together")), ("display", Value::Obj(&[("name", Value::Str("Together AI")), ("icon", Value::Str("group_work")), ("color", Value::Str("#0F6FFF")), ("textIcon", Value::Str("TG")), ("website", Value::Str("https://www.together.ai")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://api.together.xyz/settings/api-keys"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.together.xyz/v1/chat/completions")), ("validateUrl", Value::Str("https://api.together.xyz/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("meta-llama/Llama-3.3-70B-Instruct-Turbo")), ("name", Value::Str("Llama 3.3 70B Turbo"))]), Value::Obj(&[("id", Value::Str("deepseek-ai/DeepSeek-R1")), ("name", Value::Str("DeepSeek R1"))]), Value::Obj(&[("id", Value::Str("Qwen/Qwen3-235B-A22B")), ("name", Value::Str("Qwen3 235B"))]), Value::Obj(&[("id", Value::Str("meta-llama/Llama-4-Maverick-17B-128E-Instruct-FP8")), ("name", Value::Str("Llama 4 Maverick"))]), Value::Obj(&[("id", Value::Str("BAAI/bge-large-en-v1.5")), ("name", Value::Str("BGE Large EN v1.5")), ("kind", Value::Str("embedding"))]), Value::Obj(&[("id", Value::Str("togethercomputer/m2-bert-80M-8k-retrieval")), ("name", Value::Str("M2 BERT 80M 8K")), ("kind", Value::Str("embedding"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("embedding")])), ("embeddingConfig", Value::Obj(&[("baseUrl", Value::Str("https://api.together.xyz/v1/embeddings"))]))],
};
