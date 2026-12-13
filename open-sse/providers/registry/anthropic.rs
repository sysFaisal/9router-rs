//! ponytail: port dari 9router `open-sse/providers/registry/anthropic.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "anthropic";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "anthropic",
    fields: &[("id", Value::Str("anthropic")), ("priority", Value::Float(30.0)), ("alias", Value::Str("anthropic")), ("display", Value::Obj(&[("name", Value::Str("Anthropic")), ("icon", Value::Str("smart_toy")), ("color", Value::Str("#D97757")), ("textIcon", Value::Str("AN")), ("website", Value::Str("https://console.anthropic.com")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.anthropic.com/settings/keys"))]))])), ("category", Value::Str("apikey")), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.anthropic.com/v1/messages")), ("format", Value::Str("claude")), ("headers", Value::Obj(&[("anthropic-version", Value::Str("2023-06-01")), ("Anthropic-Beta", Value::Str("claude-code-20250219,interleaved-thinking-2025-05-14"))]))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("claude-sonnet-4-20250514")), ("name", Value::Str("Claude Sonnet 4"))]), Value::Obj(&[("id", Value::Str("claude-opus-4-20250514")), ("name", Value::Str("Claude Opus 4"))]), Value::Obj(&[("id", Value::Str("claude-3-5-sonnet-20241022")), ("name", Value::Str("Claude 3.5 Sonnet"))])])), ("serviceKinds", Value::Arr(&[Value::Str("llm"), Value::Str("imageToText")]))],
};
