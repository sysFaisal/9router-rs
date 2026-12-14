//! port dari 9router `open-sse/config/errorConfig.js` — 1:1.
//!
//! ERROR_TYPES, DEFAULT_ERROR_MESSAGES, BACKOFF_CONFIG, klasifikasi error persis asal.

/// OpenAI-compatible error types mapping (client-facing)
/// Format: (status_code, error_type_string, error_code_string) — persis JS:
/// `ERROR_TYPES = { 400: { type: "invalid_request_error", code: "bad_request" }, ... }`
pub const ERROR_TYPES: &[(u16, &str, &str)] = &[
    (400, "invalid_request_error", "bad_request"),
    (401, "authentication_error", "invalid_api_key"),
    (402, "billing_error", "payment_required"),
    (403, "permission_error", "insufficient_quota"),
    (404, "invalid_request_error", "model_not_found"),
    (406, "invalid_request_error", "model_not_supported"),
    (429, "rate_limit_error", "rate_limit_exceeded"),
    (500, "server_error", "internal_server_error"),
    (502, "server_error", "bad_gateway"),
    (503, "server_error", "service_unavailable"),
    (504, "server_error", "gateway_timeout"),
];

/// Default error messages per status code (client-facing)
pub const DEFAULT_ERROR_MESSAGES: &[(u16, &str)] = &[
    (400, "Bad request"),
    (401, "Invalid API key provided"),
    (402, "Payment required"),
    (403, "You exceeded your current quota"),
    (404, "Model not found"),
    (406, "Model not supported"),
    (429, "Rate limit exceeded"),
    (500, "Internal server error"),
    (502, "Bad gateway - upstream provider error"),
    (503, "Service temporarily unavailable"),
    (504, "Gateway timeout"),
];

/// Exponential backoff config for rate limits
pub const BACKOFF_CONFIG: [u32; 3] = [2000, 5 * 60 * 1000, 15];

/// Default cooldown for transient/unknown errors
pub const TRANSIENT_COOLDOWN_MS: u64 = 30 * 1000;

/// Hard cap for provider-reported rate limit cooldown
pub const MAX_RATE_LIMIT_COOLDOWN_MS: u64 = 30 * 60 * 1000;

// Cooldown durations (ms)
const COOLDOWN_LONG: u64 = 2 * 60 * 1000;
const COOLDOWN_SHORT: u64 = 5 * 1000;

// Unified error classification rules.
// Checked top-to-bottom: text rules first (by order), then status rules.
// Each rule: { text?, status?, cooldownMs?, backoff? }
//   - text: substring match (case-insensitive) on error message
//   - status: HTTP status code match
//   - cooldownMs: fixed cooldown duration
//   - backoff: true = use exponential backoff (rate limit)
pub const ERROR_RULES: &[ErrorRule] = &[
    // --- Text-based rules (checked first, order = priority) ---
    ErrorRule {
        provider: Some("codex"),
        text: Some("model is not supported when using codex with a chatgpt account"),
        cooldownMs: Some(MAX_RATE_LIMIT_COOLDOWN_MS),
        status: None,
        backoff: false,
        modelScoped: false,
    },
    // Intl gateway blocks affect the account/IP, so let the connection back off.
    ErrorRule {
        provider: Some("codebuddy-intl"),
        text: Some("request illegal"),
        backoff: true,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        provider: Some("codebuddy-intl"),
        text: Some("conversation id missing"),
        backoff: true,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    // NVIDIA NIM returns 400 with "degraded" when specific model cluster is unhealthy.
    // Lock only the degraded model (modelScoped: true) without locking the API key.
    ErrorRule {
        provider: Some("nvidia"),
        text: Some("degraded"),
        cooldownMs: Some(15 * 60 * 1000),
        modelScoped: true,
        status: None,
        backoff: false,
    },
    ErrorRule {
        text: Some("no credentials"),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        status: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("request not allowed"),
        cooldownMs: Some(COOLDOWN_SHORT),
        provider: None,
        status: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("improperly formed request"),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        status: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("rate limit"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("too many requests"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    // Groq reports a per-minute token quota (TPM) as HTTP 413 with its own
    // `rate_limit_exceeded` code in the body (#5981). Without these rules the 413
    // fell through to the request-scoped branch: no model lock, no backoff, so the
    // fallback strategy retried the same groq member first on every new request
    // for the whole quota window. The provider's own classification is authoritative.
    ErrorRule {
        text: Some("rate_limit_exceeded"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("tokens per minute"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("requests per minute"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    // Canonical Gemini/OpenAI quota wording (#5982) — "quota exceeded" never
    // matches "You exceeded your current quota", so a quota error surfacing
    // through the all-accounts-locked 503 envelope only got the generic
    // transient cooldown instead of rate-limit backoff.
    ErrorRule {
        text: Some("exceeded your current quota"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("quota exceeded"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("insufficient credit"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("credit balance is too low"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("capacity"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },
    ErrorRule {
        text: Some("overloaded"),
        backoff: true,
        provider: None,
        status: None,
        cooldownMs: None,
        modelScoped: false,
    },

    // --- Status-based rules (fallback when text doesn't match) ---
    ErrorRule {
        status: Some(401),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        text: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        status: Some(402),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        text: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        status: Some(403),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        text: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        status: Some(404),
        cooldownMs: Some(COOLDOWN_LONG),
        provider: None,
        text: None,
        backoff: false,
        modelScoped: false,
    },
    ErrorRule {
        status: Some(429),
        backoff: true,
        provider: None,
        text: None,
        cooldownMs: None,
        modelScoped: false,
    },
];

// Backward compat: COOLDOWN_MS object (used by index.js re-export)
pub const COOLDOWN_MS: CooldownMs = CooldownMs {
    unauthorized: COOLDOWN_LONG,
    paymentRequired: COOLDOWN_LONG,
    notFound: COOLDOWN_LONG,
    transient: TRANSIENT_COOLDOWN_MS,
    requestNotAllowed: COOLDOWN_SHORT,
};

#[derive(Clone, Copy)]
pub struct ErrorRule {
    pub provider: Option<&'static str>,
    pub text: Option<&'static str>,
    pub status: Option<u16>,
    pub cooldownMs: Option<u64>,
    pub backoff: bool,
    pub modelScoped: bool,
}

#[derive(Clone)]
pub struct CooldownMs {
    pub unauthorized: u64,
    pub paymentRequired: u64,
    pub notFound: u64,
    pub transient: u64,
    pub requestNotAllowed: u64,
}

pub fn module_name() -> &'static str {
    "open-sse/config/errorConfig.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_types_contains_all_codes() {
        let codes: Vec<u16> = ERROR_TYPES.iter().map(|&(code, _, _)| code).collect();
        assert!(codes.contains(&400));
        assert!(codes.contains(&401));
        assert!(codes.contains(&403));
        assert!(codes.contains(&429));
        assert!(codes.contains(&500));

    }

    #[test]
    fn test_error_types_have_strings() {
        let entries: Vec<(u16, &str, &str)> = ERROR_TYPES.to_vec();
        assert_eq!(entries[0], (400, "invalid_request_error", "bad_request"));
        assert_eq!(entries[1].1, "authentication_error");
    }

    #[test]
    fn test_default_error_messages() {
        assert_eq!(DEFAULT_ERROR_MESSAGES[0].1, "Bad request");
        assert_eq!(DEFAULT_ERROR_MESSAGES[1].1, "Invalid API key provided");
    }

    #[test]
    fn test_backoff_config() {
        assert_eq!(BACKOFF_CONFIG[0], 2000);
        assert!(BACKOFF_CONFIG[1] > 0);
    }
}
