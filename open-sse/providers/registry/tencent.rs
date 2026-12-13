//! ponytail: port dari 9router `open-sse/providers/registry/tencent.js` — data 1:1 (urutan field & nilai sama dengan JS asal).
//! ponytail: field dinamis/ekspresi di asal dikonstankan di sini.
use super::{ProviderDef, Value};

pub const PROVIDER_ID: &str = "tencent";

pub static PROVIDER: ProviderDef = ProviderDef {
    id: "tencent",
    fields: &[("id", Value::Str("tencent")), ("alias", Value::Str("hunyuan")), ("aliases", Value::Arr(&[Value::Str("hunyuan"), Value::Str("tencent-hunyuan")])), ("uiAlias", Value::Str("hunyuan")), ("display", Value::Obj(&[("name", Value::Str("Tencent Hunyuan")), ("icon", Value::Str("cloud")), ("color", Value::Str("#0052D9")), ("textIcon", Value::Str("HY")), ("website", Value::Str("https://cloud.tencent.com/product/hunyuan")), ("notice", Value::Obj(&[("apiKeyUrl", Value::Str("https://console.cloud.tencent.com/hunyuan/api-key"))]))])), ("category", Value::Str("apikey")), ("authType", Value::Str("apikey")), ("authModes", Value::Arr(&[Value::Str("apikey")])), ("transport", Value::Obj(&[("baseUrl", Value::Str("https://api.hunyuan.cloud.tencent.com/v1/chat/completions")), ("validateUrl", Value::Str("https://api.hunyuan.cloud.tencent.com/v1/models"))])), ("models", Value::Arr(&[Value::Obj(&[("id", Value::Str("hunyuan-turbos-latest")), ("name", Value::Str("Hunyuan TurboS Latest")), ("contextLength", Value::Float(200000.0))]), Value::Obj(&[("id", Value::Str("hunyuan-t1-latest")), ("name", Value::Str("Hunyuan T1 Latest")), ("contextLength", Value::Float(256000.0))])]))],
};
