//! port dari 9router `open-sse/config/kiroClient.js` — 1:1.

pub const kiro_ide_version: &str = "1.4.154";
pub const kiro_sdk_version: &str = "1.0.0";
pub const kiro_agent_os: &str = "windows";
pub const kiro_agent_os_version: &str = "10.0.26200";
pub const kiro_node_version: &str = "22.21.1";

// The IDE uses a different AWS SDK client per API: the streaming client for
// generateAssistantResponse, the runtime client for ListAvailableModels,
// ListAvailableProfiles and GetUsageLimits. Each one names itself in the User-Agent.
pub const kiro_sdk_clients: &[KiroSdkClient] = &[
    KiroSdkClient {
        api: "codewhispererstreaming",
        metrics: "E",
    },
    KiroSdkClient {
        api: "codewhispererruntime",
        metrics: "N,E",
    },
];

#[derive(Clone, Copy)]
pub struct KiroSdkClient {
    pub api: &'static str,
    pub metrics: &'static str,
}

pub fn module_name() -> &'static str {
    "open-sse/config/kiroClient.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kiro_ide_version() {
        assert_eq!(kiro_ide_version, "1.4.154");
    }

    #[test]
    fn test_kiro_sdk_clients_not_empty() {
        assert!(!kiro_sdk_clients.is_empty());
        assert_eq!(kiro_sdk_clients[0].api, "codewhispererstreaming");
        assert_eq!(kiro_sdk_clients[1].api, "codewhispererruntime");
    }
}
