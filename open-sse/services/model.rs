//! ponytail: port dari 9router `open-sse/services/model.js`

use crate::registry;
use serde_json::Value;
use std::sync::LazyLock;

// Alias→id derived from registry single-source: id→id, alias→id, aliases[]→id.
// Media-only providers without a registry transport entry keep explicit aliases here.
const MEDIA_ONLY_ALIASES: &[(&str, &str)] = &[
    ("el", "elevenlabs"),
    ("jina", "jina-ai"),
    ("jina-ai", "jina-ai"),
    ("polly", "aws-polly"),
    ("aws-polly", "aws-polly"),
];

/// `ALIAS_TO_PROVIDER_ID` asal: `{ ...MEDIA_ONLY_ALIASES }` lalu per entry
/// registry: `id→id`, `alias→id`, `aliases[]→id` (urutan persis asal).
pub fn alias_to_provider_id() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for (alias, id) in MEDIA_ONLY_ALIASES {
        map.insert(alias.to_string(), id.to_string());
    }
    for entry in registry::all() {
        map.insert(entry.id.to_string(), entry.id.to_string());
        if let Some(alias) = entry.alias() {
            map.insert(alias.to_string(), entry.id.to_string());
        }
        if let Some(aliases) = entry.get("aliases").and_then(|v| v.as_arr()) {
            for a in aliases {
                if let Some(s) = a.as_str() {
                    map.insert(s.to_string(), entry.id.to_string());
                }
            }
        }
    }
    map
}

static ALIAS_TO_PROVIDER_ID: LazyLock<std::collections::HashMap<String, String>> =
    LazyLock::new(alias_to_provider_id);

const BUILTIN_MODEL_ALIASES: &[(&str, &str)] = &[("grok-build", "gcli/grok-build")];

/**
 * Resolve provider alias to provider ID
 */
pub fn resolve_provider_alias(alias_or_id: &str) -> String {
    ALIAS_TO_PROVIDER_ID
        .get(alias_or_id)
        .cloned()
        .unwrap_or_else(|| alias_or_id.to_string())
}

/// Hasil `parseModel` asal: `{ provider, model, isAlias, providerAlias }`
/// (null di JS → `None` di Rust).
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedModel {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub is_alias: bool,
    pub provider_alias: Option<String>,
}

/**
 * Parse model string: "alias/model" or "provider/model" or just alias
 */
pub fn parse_model(model_str: Option<&str>) -> ParsedModel {
    let model_str = match model_str {
        Some(s) if !s.is_empty() => s,
        _ => {
            return ParsedModel {
                provider: None,
                model: None,
                is_alias: false,
                provider_alias: None,
            }
        }
    };

    // Check if standard format: provider/model or alias/model
    if let Some(first_slash) = model_str.find('/') {
        let provider_or_alias = &model_str[..first_slash];
        let model = &model_str[first_slash + 1..];
        return ParsedModel {
            provider: Some(resolve_provider_alias(provider_or_alias)),
            model: Some(model.to_string()),
            is_alias: false,
            provider_alias: Some(provider_or_alias.to_string()),
        };
    }

    // Alias format (model alias, not provider alias)
    ParsedModel {
        provider: None,
        model: Some(model_str.to_string()),
        is_alias: true,
        provider_alias: None,
    }
}

/// Hasil resolve alias: `{ provider, model }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderModel {
    pub provider: String,
    pub model: String,
}

fn resolve_from_pairs(alias: &str, pairs: &[(&str, &str)]) -> Option<ProviderModel> {
    let resolved = pairs.iter().find(|(k, _)| *k == alias).map(|(_, v)| *v)?;
    let first_slash = resolved.find('/')?;
    Some(ProviderModel {
        provider: resolve_provider_alias(&resolved[..first_slash]),
        model: resolved[first_slash + 1..].to_string(),
    })
}

/**
 * Resolve model alias from aliases object
 * Format: { "alias": "provider/model" }
 */
pub fn resolve_model_alias_from_map(alias: &str, aliases: Option<&Value>) -> Option<ProviderModel> {
    let aliases = aliases?;
    let resolved = aliases.get(alias)?;

    // Resolved value is "provider/model" format
    if let Some(s) = resolved.as_str() {
        if s.contains('/') {
            let first_slash = s.find('/').unwrap();
            return Some(ProviderModel {
                provider: resolve_provider_alias(&s[..first_slash]),
                model: s[first_slash + 1..].to_string(),
            });
        }
        return None;
    }

    // Or object { provider, model }
    let obj = resolved.as_object()?;
    if obj.contains_key("provider") && obj.contains_key("model") {
        let provider = obj.get("provider").and_then(|v| v.as_str())?;
        let model = obj.get("model").and_then(|v| v.as_str())?;
        return Some(ProviderModel {
            provider: resolve_provider_alias(provider),
            model: model.to_string(),
        });
    }
    None
}

/**
 * Get full model info (parse or resolve)
 * @param aliasesOrGetter - Aliases object or async function to get aliases.
 *
 * Di Rust getter berupa `Option<&Value>` yang sudah ter-resolve pemanggil
 * (async closure JS tidak punya padanan sinkron di sini); `None` setara
 * getter mengembalikan undefined. Urutan fallback persis asal:
 * aliases pemanggil → BUILTIN_MODEL_ALIASES → inferProviderFromModelName.
 */
pub fn get_model_info_core(model_str: Option<&str>, aliases: Option<&Value>) -> ProviderModel {
    let parsed = parse_model(model_str);

    if !parsed.is_alias {
        return ProviderModel {
            provider: parsed.provider.unwrap_or_default(),
            model: parsed.model.unwrap_or_default(),
        };
    }

    let model = parsed.model.clone().unwrap_or_default();

    // Resolve alias
    let resolved = resolve_model_alias_from_map(&model, aliases)
        .or_else(|| resolve_from_pairs(&model, BUILTIN_MODEL_ALIASES));
    if let Some(r) = resolved {
        return r;
    }

    // Fallback: infer provider from model name prefix
    ProviderModel {
        provider: infer_provider_from_model_name(Some(&model)),
        model,
    }
}

// Config-driven prefix → provider inference (first match wins, fallback "openai").
// Pola regex asal diimplementasikan sebagai predikat persis ekuivalen
// (stdlib tanpa crate regex): `^x$` → sama persis; `^x` → prefix; alternasi
// `(us|eu|ap|global)\.(anthropic|meta|amazon|mistral|xai)\.` dan `^gpt-[56]\.`
// dicek per segmen.
fn model_prefix_provider(m: &str) -> Option<&'static str> {
    // Codex CLI sends this bare virtual model for auto-review - keep it on OAuth Codex (#1398).
    if m == "codex-auto-review" {
        return Some("codex");
    }
    // Codex-only GPT model slugs: present in backend-api/codex/models but not on the
    // OpenAI API. Without these rules a bare model id (e.g. "gpt-5.6-terra" from the
    // Codex CLI /model picker) resolves to provider "openai", which 404s for users that
    // only have a Codex OAuth account and no OpenAI API key (#4405).
    if model_prefix_matches(m, MODEL_PREFIX_PATTERNS[1]) {
        return Some("codex");
    }
    if m.starts_with("gpt-6-") {
        return Some("codex");
    }
    if m.starts_with("gpt-daybreak-") {
        return Some("codex");
    }
    if m.starts_with("gpt-reserve") {
        return Some("codex");
    }
    // Claude Code / Bedrock etc. (urutan mengikuti MODEL_PREFIX_PROVIDERS asal)
    if m.starts_with("claude-") {
        return Some("anthropic");
    }
    if model_prefix_matches(m, MODEL_PREFIX_PATTERNS[6]) {
        return Some("bedrock");
    }
    if m.starts_with("gemini-") {
        return Some("gemini");
    }
    if m.starts_with("gpt-") {
        return Some("openai");
    }
    if model_prefix_matches(m, MODEL_PREFIX_PATTERNS[9]) {
        return Some("openai");
    }
    if m.starts_with("deepseek-") {
        return Some("openrouter");
    }
    None
}

// Pola regex asal untuk cabang yang tidak bisa prefix biasa (indeks sesuai
// MODEL_PREFIX_PROVIDERS asal: 1 = /^gpt-[56]\./, 6 = bedrock, 9 = /^o[134]/).
const MODEL_PREFIX_PATTERNS: [&str; 11] = [
    "^codex-auto-review$",
    "^gpt-[56]\\.",
    "^gpt-6-",
    "^gpt-daybreak-",
    "^gpt-reserve",
    "^claude-",
    "^(us|eu|ap|global)\\.(anthropic|meta|amazon|mistral|xai)\\.",
    "^gemini-",
    "^gpt-",
    "^o[134]",
    "^deepseek-",
];

fn model_prefix_matches(m: &str, pattern: &str) -> bool {
    match pattern {
        "^gpt-[56]\\." => {
            m.len() >= 6
                && m.starts_with("gpt-")
                && matches!(m.as_bytes()[4], b'5' | b'6')
                && m.as_bytes()[5] == b'.'
        }
        "^(us|eu|ap|global)\\.(anthropic|mistral|amazon|meta|xai)\\."
        | "^(us|eu|ap|global)\\.(anthropic|meta|amazon|mistral|xai)\\." => {
            const REGIONS: &[&str] = &["us", "eu", "ap", "global"];
            const VENDORS: &[&str] = &["anthropic", "meta", "amazon", "mistral", "xai"];
            let Some(dot) = m.find('.') else { return false };
            if !REGIONS.contains(&&m[..dot]) {
                return false;
            }
            let rest = &m[dot + 1..];
            let Some(dot2) = rest.find('.') else { return false };
            VENDORS.contains(&&rest[..dot2])
        }
        "^o[134]" => {
            m.len() >= 2 && m.starts_with('o') && matches!(m.as_bytes()[1], b'1' | b'3' | b'4')
        }
        _ => false,
    }
}

/**
 * Infer provider from model name prefix
 * Used as fallback when no provider prefix or alias is given
 */
pub fn infer_provider_from_model_name(model_name: Option<&str>) -> String {
    let model_name = match model_name {
        Some(s) if !s.is_empty() => s,
        _ => return "openai".to_string(),
    };
    let m = model_name.to_lowercase();
    model_prefix_provider(&m)
        .map(str::to_string)
        .unwrap_or_else(|| "openai".to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/services/model.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_provider_model() {
        let p = parse_model(Some("openai/gpt-4o"));
        assert_eq!(p.provider.as_deref(), Some("openai"));
        assert_eq!(p.model.as_deref(), Some("gpt-4o"));
        assert!(!p.is_alias);
        assert_eq!(p.provider_alias.as_deref(), Some("openai"));
    }

    #[test]
    fn parse_empty_and_alias() {
        let p = parse_model(None);
        assert_eq!(p.provider, None);
        assert_eq!(p.model, None);
        assert!(!p.is_alias);
        let p = parse_model(Some("gpt-4o"));
        assert!(p.is_alias);
        assert_eq!(p.model.as_deref(), Some("gpt-4o"));
    }

    #[test]
    fn resolve_aliases() {
        assert_eq!(resolve_provider_alias("el"), "elevenlabs");
        assert_eq!(resolve_provider_alias("jina"), "jina-ai");
        // alias registry: codex id ada; "kr" alias kiro (bila terdaftar)
        assert_eq!(resolve_provider_alias("openai"), "openai");
        assert_eq!(resolve_provider_alias("tidak-ada-xyz"), "tidak-ada-xyz");
    }

    #[test]
    fn model_info_fallbacks() {
        // builtin alias grok-build → gcli/grok-build
        let r = get_model_info_core(Some("grok-build"), None);
        assert_eq!(r.provider, "grok-cli"); // resolveProviderAlias("gcli") -> id grok-cli (persis JS)
        assert_eq!(r.model, "grok-build");
        // infer prefix
        assert_eq!(infer_provider_from_model_name(Some("gpt-5.6-terra")), "codex");
        assert_eq!(infer_provider_from_model_name(Some("gpt-6-x")), "codex");
        assert_eq!(infer_provider_from_model_name(Some("claude-sonnet-4-6")), "anthropic");
        assert_eq!(
            infer_provider_from_model_name(Some("us.anthropic.claude-sonnet-4-6")),
            "bedrock"
        );
        assert_eq!(infer_provider_from_model_name(Some("gemini-2.5")), "gemini");
        assert_eq!(infer_provider_from_model_name(Some("deepseek-r1")), "openrouter");
        assert_eq!(infer_provider_from_model_name(Some("o3-mini")), "openai");
        assert_eq!(infer_provider_from_model_name(None), "openai");
        // aliases object pemanggil menang atas builtin/infer
        let aliases = serde_json::json!({ "m1": "anthropic/claude-x" });
        let r = get_model_info_core(Some("m1"), Some(&aliases));
        assert_eq!(r.provider, "anthropic");
        assert_eq!(r.model, "claude-x");
    }
}
