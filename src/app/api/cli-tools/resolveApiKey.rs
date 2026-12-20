//! Port resolveCliApiKey (36 baris): caller key > first active api key > "".
use serde_json::Value;
pub async fn resolve_cli_api_key(db: &crate::db::driver::DbPool, caller: Option<&str>) -> String {
    if let Some(k) = caller {
        let t = k.trim();
        if !t.is_empty() && t != "sk_9router" {
            return t.to_string();
        }
    }
    if let Ok(keys) = crate::db::repos::apiKeysRepo::get_api_keys(db).await {
        if let Some(k) = keys
            .iter()
            .find(|x| x.get("isActive").and_then(Value::as_bool) == Some(true))
        {
            if let Some(s) = k.get("key").and_then(Value::as_str) {
                return s.to_string();
            }
        }
    }
    String::new()
}
