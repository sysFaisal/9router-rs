//! ponytail: port dari 9router `open-sse/providers/registry/gitlab.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "gitlab";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "gitlab",
    fields: &[("id", Value::Str("gitlab")), ("hidden", Value::Bool(true)), ("priority", Value::Float(100.0)), ("display", Value::Obj(&[("name", Value::Str("GitLab Duo")), ("icon", Value::Str("code")), ("color", Value::Str("#FC6D26")), ("textIcon", Value::Str("GL")), ("website", Value::Str("https://gitlab.com")), ("notice", Value::Obj(&[("signupUrl", Value::Str("https://gitlab.com"))]))])), ("category", Value::Str("oauth")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://gitlab.com/api/v4/chat/completions")), ("auth", Value::Obj(&[("combined", Value::Bool(true)), ("header", Value::Str("Authorization")), ("scheme", Value::Str("bearer"))]))])), ("oauth", Value::Obj(&[("defaultBaseUrl", Value::Str("https://gitlab.com")), ("authorizeUrlPath", Value::Str("/oauth/authorize")), ("tokenUrlPath", Value::Str("/oauth/token")), ("userInfoUrlPath", Value::Str("/api/v4/user")), ("scope", Value::Str("api read_user")), ("codeChallengeMethod", Value::Str("S256"))]))],
};
