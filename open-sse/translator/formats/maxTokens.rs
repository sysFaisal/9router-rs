//! Port dari 9router `open-sse/translator/formats/maxTokens.js`.
//!
//! JS asal mengimpor `DEFAULT_MAX_TOKENS`/`DEFAULT_MIN_TOKENS` dari
//! `config/runtimeConfig.js` (64000/32000, runtimeConfig.js:127-128).
//! `open-sse/config/runtimeConfig.rs` di 9router-rs masih stub Fase 0 dan di luar
//! scope slice ini, jadi nilai konstanta asal disalin di sini mengikuti pola
//! yang sama seperti `executors/base.rs` menyalin konstanta runtimeConfig
//! yang ia pakai — pindahkan ke import config saat file config itu diport.
//!
//! ponytail: konstanta lokal 64000/32000 dari `config/runtimeConfig.js` asal;
//! upgrade path: ganti dengan import `crate::…::config::runtime_config` saat
//! file config tersebut diport (di luar scope slice translator ini).

/// `DEFAULT_MAX_TOKENS` (`config/runtimeConfig.js` asal, nilai 64000).
pub const DEFAULT_MAX_TOKENS: u64 = 64000;
/// `DEFAULT_MIN_TOKENS` (`config/runtimeConfig.js` asal, nilai 32000).
pub const DEFAULT_MIN_TOKENS: u64 = 32000;

/// `adjustMaxTokens(body, ceiling?)` — Adjust max_tokens based on request context.
/// Nilai return mengikuti JS: selalu number (bukan null).
pub fn adjust_max_tokens(body: &serde_json::Value, ceiling: Option<u64>) -> u64 {
    let ceiling = ceiling.unwrap_or(DEFAULT_MAX_TOKENS);
    let mut max_tokens = body
        .get("max_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_MAX_TOKENS);

    // Auto-increase for tool calling to prevent truncated arguments (min never above max)
    if body.get("tools").is_some_and(|t| t.as_array().is_some_and(|a| !a.is_empty()))
        && max_tokens < DEFAULT_MIN_TOKENS
    {
        max_tokens = DEFAULT_MIN_TOKENS;
    }

    // Ensure max_tokens > thinking.budget_tokens (Claude API requirement)
    // Claude API requires strictly greater, so add buffer instead of using the
    // ceiling which could equal budget_tokens when budget_tokens >= ceiling
    if let Some(budget) = body
        .get("thinking")
        .and_then(|t| t.get("budget_tokens"))
        .and_then(|v| v.as_u64())
    {
        if budget > 0 && max_tokens <= budget {
            max_tokens = budget + 1024;
        }
    }

    // Never exceed the ceiling
    if max_tokens > ceiling {
        max_tokens = ceiling;
    }

    max_tokens
}
