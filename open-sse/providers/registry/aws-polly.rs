//! ponytail: port dari 9router `open-sse/providers/registry/aws-polly.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "aws-polly";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "aws-polly",
    fields: &[("id", Value::Str("aws-polly")), ("alias", Value::Str("polly")), ("display", Value::Obj(&[("name", Value::Str("AWS Polly")), ("icon", Value::Str("record_voice_over")), ("color", Value::Str("#FF9900")), ("textIcon", Value::Str("PL")), ("website", Value::Str("https://aws.amazon.com/polly/")), ("notice", Value::Obj(&[("text", Value::Str("Use AWS Secret Access Key as API key; set providerSpecificData.accessKeyId and optional region.")), ("apiKeyUrl", Value::Str("https://console.aws.amazon.com/iam/home#/security_credentials"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("serviceKinds", Value::Arr(&[Value::Str("tts")])), ("ttsConfig", Value::Obj(&[("baseUrl", Value::Str("https://polly.{region}.amazonaws.com/v1/speech")), ("authType", Value::Str("apikey")), ("authHeader", Value::Str("aws-sigv4")), ("format", Value::Str("aws-polly")), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("standard")), ("name", Value::Str("Standard"))]), Value::Obj(&[("id", Value::Str("neural")), ("name", Value::Str("Neural"))]), Value::Obj(&[("id", Value::Str("long-form")), ("name", Value::Str("Long-form"))]), Value::Obj(&[("id", Value::Str("generative")), ("name", Value::Str("Generative"))])]))])), ("hasProviderSpecificData", Value::Bool(true))],
};
