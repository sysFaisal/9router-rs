//! ponytail: port dari 9router `open-sse/providers/registry/zed.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "zed";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "zed",
    fields: &[("id", Value::Str("zed")), ("priority", Value::Float(999.0)), ("alias", Value::Str("zd")), ("uiAlias", Value::Str("zd")), ("display", Value::Obj(&[("name", Value::Str("Zed")), ("icon", Value::Str("code")), ("color", Value::Str("#A855F7")), ("website", Value::Str("https://zed.dev")), ("notice", Value::Obj(&[("signupUrl", Value::Str("https://zed.dev/native_app_signin"))]))])), ("category", Value::Str("oauth")), ("authType", Value::Str("oauth")), ("hasOAuth", Value::Bool(true)), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://cloud.zed.dev/completions")), ("format", Value::Str("openai")), ("forceStream", Value::Bool(true)), ("headers", Value::Obj(&[("content-type", Value::Str("application/json"))])), ("auth", Value::Obj(&[("combined", Value::Bool(true)), ("header", Value::Str("Authorization")), ("scheme", Value::Str("<user_id> <access_token>"))])), ("usage", Value::Obj(&[("url", Value::Str("https://cloud.zed.dev/client/users/me"))])), ("modelsUrl", Value::Str("https://cloud.zed.dev/models"))])), ("models", Value::Arr(&[])), ("passthroughModels", Value::Bool(true)), ("oauth", Value::Obj(&[("authorizeUrl", Value::Str("https://zed.dev/native_app_signin")), ("platform", Value::Str("zed")), ("rsaKeyExchange", Value::Bool(true))])), ("features", Value::Obj(&[("usage", Value::Bool(true))]))],
};
