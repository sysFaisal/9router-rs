//! Port dari 9router `providers/suggested-models/filters.js`.
use serde_json::{json, Value};
const KNOWN_FREE_OPENCODE_MODELS: &[&str] = &["big-pickle"];
const DEAD_FREE_OPENCODE_MODELS: &[&str] = &["deepseek-v4-flash-free"];
fn sid(m: &Value) -> String {
    m.get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}
fn sname(m: &Value) -> String {
    m.get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| sid(m))
}
pub fn filter_models(kind: &str, models: &[Value]) -> Option<Vec<Value>> {
    match kind {
        "openrouter-free" => {
            let mut out:Vec<Value>=models.iter().filter(|m|m.get("pricing").and_then(|p|p.get("prompt")).and_then(Value::as_str)==Some("0")&&m.get("pricing").and_then(|p|p.get("completion")).and_then(Value::as_str)==Some("0")&&m.get("context_length").and_then(Value::as_i64).unwrap_or(0)>=200000).map(|m|json!({"id":sid(m),"name":sname(m),"contextLength":m.get("context_length").cloned().unwrap_or(Value::Null)})).collect();
            out.sort_by(|a, b| {
                b.get("contextLength")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .cmp(&a.get("contextLength").and_then(Value::as_i64).unwrap_or(0))
            });
            Some(out)
        }
        "opencode-free" => Some(
            models
                .iter()
                .filter(|m| {
                    let id = sid(m);
                    (id.ends_with("-free") || KNOWN_FREE_OPENCODE_MODELS.contains(&id.as_str()))
                        && !DEAD_FREE_OPENCODE_MODELS.contains(&id.as_str())
                })
                .map(|m| json!({"id":sid(m),"name":sid(m)}))
                .collect(),
        ),
        "opencode-go" => Some(
            models
                .iter()
                .filter(|m| m.get("id").and_then(Value::as_str).is_some())
                .map(|m| json!({"id":sid(m),"name":sid(m)}))
                .collect(),
        ),
        "mimo-free" => Some(
            models
                .iter()
                .filter(|m| sid(m).starts_with("mimo") || sname(m).to_lowercase().contains("mimo"))
                .map(|m| json!({"id":sid(m),"name":sname(m)}))
                .collect(),
        ),
        "minimax-code" => {
            let env = models.first().cloned().unwrap_or(Value::Null);
            let arr = env
                .get("providers")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let p = arr
                .iter()
                .find(|x| x.get("providerId").and_then(Value::as_str) == Some("minimax"));
            let ms = p
                .and_then(|x| x.get("config"))
                .and_then(|c| c.get("models"))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let mut out:Vec<Value>=ms.iter().filter(|(id,m)|!id.trim().is_empty()&&m.is_object()).map(|(id,m)|{let mut o=json!({"id":id,"name":m.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(||id.clone())});if let Some(c)=m.get("limit").and_then(|l|l.get("context")).and_then(Value::as_i64){o["contextLength"]=json!(c);}o}).collect();
            out.sort_by(|a, b| {
                b.get("contextLength")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .cmp(&a.get("contextLength").and_then(Value::as_i64).unwrap_or(0))
            });
            Some(out)
        }
        "airforce-free" => {
            let mut out:Vec<Value>=models.iter().filter(|m|(m.get("tier").and_then(Value::as_str)==Some("free")||sid(m).ends_with(":free"))&&m.get("supports_chat").and_then(Value::as_bool)==Some(true)&&matches!(m.get("media_type").and_then(Value::as_str),None|Some("chat")|Some("text"))).map(|m|json!({"id":sid(m),"name":sname(m),"contextLength":m.get("context_length").cloned().unwrap_or(Value::Null)})).collect();
            out.sort_by(|a, b| sid(a).cmp(&sid(b)));
            Some(out)
        }
        "nous-free" => Some(crate::open_sse_services_nous::normalize_nous_free_models(
            Some(&Value::Array(models.to_vec())),
        )),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_basic() {
        assert!(
            filter_models("opencode-free", &[json!({"id":"x-free"})])
                .unwrap()
                .len()
                == 1
        );
        assert!(filter_models("nope", &[]).is_none());
    }
}
