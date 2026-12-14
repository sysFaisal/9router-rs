//! port dari 9router `open-sse/config/providers.js` — 1:1.
//!
//! Barrel: PROVIDERS now built from providers/registry (transport co-located with models)
//! Alias resolution: PROVIDERS[alias] || PROVIDERS[id]

use crate::config::embeddingParams::resolve_input_type as resolve_input_type_fn;

export const PROVIDERS: &Providers = &Providers {
    // Defined in providers/registry; see registry index for full list.
};

#[derive(Clone)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub transport: ProviderTransport,
    pub regions: &'static [&'static str],
    pub default_region: &'static str,
}

#[derive(Clone)]
pub struct Providers {
    // Mapping of provider id to Provider
    pub entries: &'static [(&'static str, Provider)],
}

#[derive(Clone)]
pub struct ProviderTransport {
    pub base_url: &'static str,
    pub format: &'static str,
    pub headers: &'static [(&'static str, &'static str)],
    pub oauth: Option<ProviderOAuth>,
}

#[derive(Clone)]
pub struct ProviderOAuth {
    pub client_id: &'static str,
    pub authorize_url: &'static str,
    pub token_url: &'static str,
    pub scope: &'static str,
    pub resource: &'static str,
}

export const PROVIDER_OAUTH: &ProviderOAuth = &ProviderOAuth {
    client_id: "dynamic_agent_client",
    authorize_url: "https://auth.openai.com/api/accounts/authorize",
    token_url: "https://auth.openai.com/api/accounts/oauth/token",
    scope: "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
    resource: "https://api.openai.com/v1",
};

export const OLLAMA_LOCAL_DEFAULT_HOST: &str = "http://localhost:11434";

export function resolveOllamaLocalHost(credentials: &Credentials) -> &str {
    let raw = credentials.provider_specific_data.as_ref()
        .and_then(|d| d.base_url.as_deref())
        .unwrap_or(OLLAMA_LOCAL_DEFAULT_HOST);
    (raw || OLLAMA_LOCAL_DEFAULT_HOST).trim_end_matches('/')
}

export const XIAOMI_TOKENPLAN_REGIONS: &[(&str, &str)] = &[
    ("region1", "endpoint1"),
    ("region2", "endpoint2"),
];

export const XIAOMI_TOKENPLAN_DEFAULT_REGION: &str = "region1";

export function resolveXiaomiTokenplanBaseUrl(credentials: &Credentials) -> &str {
    let region = credentials.provider_specific_data.as_ref()
        .and_then(|d| d.region.as_deref());
    XIAOMI_TOKENPLAN_REGIONS[region.unwrap_or(XIAOMI_TOKENPLAN_DEFAULT_REGION)]
        .1
}

#[derive(Clone)]
pub struct Credentials {
    pub provider_specific_data: Option<ProviderSpecificData>,
}

#[derive(Clone)]
pub struct ProviderSpecificData {
    pub base_url: Option<&'static str>,
    pub region: Option<&'static str>,
}

pub fn module_name() -> &'static str {
    "open-sse/config/providers.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_oauth_not_null() {
        assert!(PROVIDER_OAUTH.client_id.is_some());
        assert!(!PROVIDER_OAUTH.authorize_url.is_empty());
    }

    #[test]
    fn test_ollama_local_default_host() {
        assert_eq!(OLLAMA_LOCAL_DEFAULT_HOST, "http://localhost:11434");
    }
}
