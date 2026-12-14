//! Port dari 9router `open-sse/providers/azureDeployment.js` (9 baris).

use serde_json::Value;

/// `parseAzureDeploymentNames(names)` asal: split koma, trim, buang
/// kosong, dedup (urutan pertama dipertahankan, seperti `[...new Set()]`).
pub fn parse_azure_deployment_names(names: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in names.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// `getAzureDeploymentPool(data)` asal: hanya mode `"pool"` dengan
/// `enabledModels` array; nama non-string/kosong dibuang, sisanya di-trim.
pub fn get_azure_deployment_pool(data: Option<&Value>) -> Vec<String> {
    let Some(data) = data else { return Vec::new() };
    let is_pool = data.get("deploymentMode").and_then(|v| v.as_str()) == Some("pool");
    if !is_pool {
        return Vec::new();
    }
    match data.get("enabledModels").and_then(|v| v.as_array()) {
        Some(models) => models
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|name| !name.trim().is_empty())
            .map(|name| name.trim().to_string())
            .collect(),
        None => Vec::new(),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/providers/azureDeployment.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_names_dedupes_and_trims() {
        assert_eq!(
            parse_azure_deployment_names(" gpt-4o ,gpt-4o, , gpt-35-turbo "),
            vec!["gpt-4o".to_string(), "gpt-35-turbo".to_string()]
        );
        assert!(parse_azure_deployment_names("").is_empty());
        assert!(parse_azure_deployment_names(", ,").is_empty());
    }

    #[test]
    fn pool_only_in_pool_mode() {
        assert_eq!(
            get_azure_deployment_pool(Some(&json!({
                "deploymentMode": "pool",
                "enabledModels": [" gpt-4o ", "", 42, "gpt-35-turbo"]
            }))),
            vec!["gpt-4o".to_string(), "gpt-35-turbo".to_string()]
        );
        assert!(get_azure_deployment_pool(Some(&json!({
            "deploymentMode": "single",
            "enabledModels": ["gpt-4o"]
        })))
        .is_empty());
        assert!(get_azure_deployment_pool(Some(&json!({
            "deploymentMode": "pool"
        })))
        .is_empty());
        assert!(get_azure_deployment_pool(None).is_empty());
    }
}
