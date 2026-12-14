//! port dari 9router `open-sse/config/chatgpt.js` — 1:1.

pub const chatgpt_issuer: &str = "https://auth.openai.com";
pub const chatgpt_token_url: &str = "https://auth.openai.com/api/accounts/oauth/token";
pub const chatgpt_authorize_url: &str = "https://auth.openai.com/api/accounts/authorize";
pub const chatgpt_jwks_url: &str = "https://auth.openai.com/.well-known/jwks.json";
pub const chatgpt_resource: &str = "https://api.openai.com/v1";
pub const chatgpt_responses_url: &str = "https://api.openai.com/v1/responses";
pub const chatgpt_plan_scope: &str = "chatgpt.tokens.use.direct";
pub const chatgpt_scopes: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
pub const chatgpt_client_id: &str = "dynamic_agent_client";
pub const chatgpt_agent_name: &str = "ChatGPT";
pub const chatgpt_fixed_port: u16 = 1456;

pub fn has_chat_gpt_plan_scope(scopes: &[&str]) -> bool {
    scopes.contains(&chatgpt_plan_scope)
}

pub fn module_name() -> &'static str {
    "open-sse/config/chatgpt.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chatgpt_constants() {
        assert_eq!(chatgpt_issuer, "https://auth.openai.com");
        assert_eq!(chatgpt_fixed_port, 1456);
        assert_eq!(chatgpt_plan_scope, "chatgpt.tokens.use.direct");
    }

    #[test]
    fn test_has_chat_gpt_plan_scope() {
        let scopes = ["openid", "profile", "email", "offline_access", "chatgpt.tokens.use.direct"];
        assert!(has_chat_gpt_plan_scope(&scopes));
        assert!(!has_chat_gpt_plan_scope(&["openid"]));
    }
}
