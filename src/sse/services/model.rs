//! Port dari 9router `src/sse/services/model.js` + core `open-sse/services/model.js`.
//! JS name mapping: parseModel -> parse_model, resolveProviderAlias ->
//! resolve_provider_id (lihat auth.rs), resolveModelAlias ->
//! resolve_model_alias, getModelInfo -> get_model_info,
//! getComboModels -> get_combo_models, getModelInfoCore -> get_model_info_core,
//! fallbackToClaudeOAuth -> fallback_to_claude_oauth.

#![allow(dead_code)]

use anyhow::Result;
use serde_json::Value;

use crate::db::driver::DbPool;
use super::auth::resolve_provider_id;

/// `parseModel()` hasil: mirror object JS.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedModel {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub is_alias: bool,
    pub provider_alias: Option<String>,
}

/// `getModelInfo()` hasil.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelInfo {
    pub provider: Option<String>,
    pub model: Option<String>,
}

/// Override lokal (src/sse/services/model.js).
const LOCAL_PROVIDER_ALIASES: &[(&str, &str)] = &[
    ("xmtp", "xiaomi-tokenplan"),
    ("xiaomi-tokenplan", "xiaomi-tokenplan"),
];

/// Builtin model alias -> "provider/model" (open-sse/services/model.js).
const BUILTIN_MODEL_ALIASES: &[(&str, &str)] = &[("grok-build", "gcli/grok-build")];

fn local_provider_alias(alias: &str) -> Option<&'static str> {
    LOCAL_PROVIDER_ALIASES
        .iter()
        .find(|(k, _)| *k == alias)
        .map(|(_, v)| *v)
}

/// `parseModel(modelStr)` core + override lokal, 1:1.
pub fn parse_model(model_str: &str) -> ParsedModel {
    if model_str.is_empty() {
        return ParsedModel {
            provider: None,
            model: None,
            is_alias: false,
            provider_alias: None,
        };
    }
    if let Some(pos) = model_str.find('/') {
        let provider_or_alias = &model_str[..pos];
        let model = &model_str[pos + 1..];
        let provider = local_provider_alias(provider_or_alias)
            .map(|s| s.to_string())
            .unwrap_or_else(|| resolve_provider_id(provider_or_alias));
        return ParsedModel {
            provider: Some(provider),
            model: Some(model.to_string()),
            is_alias: false,
            provider_alias: Some(provider_or_alias.to_string()),
        };
    }
    ParsedModel {
        provider: None,
        model: Some(model_str.to_string()),
        is_alias: true,
        provider_alias: None,
    }
}

/// `resolveModelAliasFromMap(alias, aliases)`: "provider/model" atau {provider, model}.
pub fn resolve_model_alias_from_map(alias: &str, aliases: &Value) -> Option<ModelInfo> {
    let resolved = aliases.get(alias)?;
    if let Some(s) = resolved.as_str() {
        let pos = s.find('/')?;
        return Some(ModelInfo {
            provider: Some(resolve_provider_id(&s[..pos])),
            model: Some(s[pos + 1..].to_string()),
        });
    }
    let provider = resolved.get("provider").and_then(Value::as_str)?;
    let model = resolved.get("model").and_then(Value::as_str)?;
    Some(ModelInfo {
        provider: Some(resolve_provider_id(provider)),
        model: Some(model.to_string()),
    })
}

/// `resolveModelAlias(alias)` dari DB (getModelAliases).
pub async fn resolve_model_alias(db: &DbPool, alias: &str) -> Result<Option<ModelInfo>> {
    let aliases = crate::db::repos::aliasRepo::get_model_aliases(db).await?;
    Ok(resolve_model_alias_from_map(alias, &aliases))
}

fn builtin_alias(alias: &str) -> Option<ModelInfo> {
    let (_, target) = BUILTIN_MODEL_ALIASES.iter().find(|(k, _)| *k == alias)?;
    let pos = target.find('/')?;
    Some(ModelInfo {
        provider: Some(resolve_provider_id(&target[..pos])),
        model: Some(target[pos + 1..].to_string()),
    })
}

/// `getModelInfoCore(modelStr, aliasesOrGetter)` dengan aliases object.
pub fn get_model_info_core(model_str: &str, aliases: &Value) -> ModelInfo {
    let parsed = parse_model(model_str);
    if !parsed.is_alias {
        return ModelInfo {
            provider: parsed.provider,
            model: parsed.model,
        };
    }
    let model = parsed.model.clone().unwrap_or_default();
    if let Some(info) = resolve_model_alias_from_map(&model, aliases).or_else(|| builtin_alias(&model)) {
        return info;
    }
    ModelInfo {
        provider: Some(infer_provider_from_model_name(&model).to_string()),
        model: Some(model),
    }
}

/// `inferProviderFromModelName` — urutan mengikuti MODEL_PREFIX_PROVIDERS asal.
pub fn infer_provider_from_model_name(model_name: &str) -> &'static str {
    let m = model_name.to_lowercase();
    if m == "codex-auto-review" {
        return "codex";
    }
    if m.starts_with("gpt-5.") || m.starts_with("gpt-6.") || m.starts_with("gpt-6-") {
        return "codex";
    }
    if m.starts_with("gpt-daybreak-") || m.starts_with("gpt-reserve") {
        return "codex";
    }
    if m.starts_with("claude-") {
        return "anthropic";
    }
    {
        let parts: Vec<&str> = m.splitn(3, '.').collect();
        if parts.len() >= 3
            && ["us", "eu", "ap", "global"].contains(&parts[0])
            && ["anthropic", "meta", "amazon", "mistral", "xai"].contains(&parts[1])
        {
            return "bedrock";
        }
    }
    if m.starts_with("gemini-") {
        return "gemini";
    }
    if m.starts_with("gpt-") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") {
        return "openai";
    }
    if m.starts_with("deepseek-") {
        return "openrouter";
    }
    "openai"
}

fn is_reserved_prefix(alias: &str) -> bool {
    if local_provider_alias(alias).is_some() {
        return true;
    }
    for def in crate::registry::all() {
        if def.id == alias || def.alias() == Some(alias) || def.ui_alias() == Some(alias) {
            return true;
        }
        if let Some(list) = def.get("aliases").and_then(|v| v.as_arr()) {
            if list.iter().any(|v| v.as_str() == Some(alias)) {
                return true;
            }
        }
    }
    false
}

/// `getModelInfo(modelStr)`: provider-node prefix (bukan reserved) ->
/// combo (provider null) -> alias map/builtin -> infer + claude-oauth fallback.
pub async fn get_model_info(db: &DbPool, model_str: &str) -> Result<ModelInfo> {
    let parsed = parse_model(model_str);

    if !parsed.is_alias {
        if let (Some(alias), Some(model)) = (&parsed.provider_alias, &parsed.model) {
            if !is_reserved_prefix(alias) {
                for node_type in ["openai-compatible", "anthropic-compatible", "custom-embedding"] {
                    let filter = serde_json::json!({ "type": node_type });
                    let nodes = crate::db::repos::nodesRepo::get_provider_nodes(db, &filter).await?;
                    if let Some(node) = nodes
                        .iter()
                        .find(|n| n.get("prefix").and_then(Value::as_str) == Some(alias.as_str()))
                    {
                        let id = node.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                        return Ok(ModelInfo {
                            provider: Some(id),
                            model: Some(model.clone()),
                        });
                    }
                }
            }
        }
        return Ok(ModelInfo {
            provider: parsed.provider,
            model: parsed.model,
        });
    }

    let model = parsed.model.clone().unwrap_or_default();
    if crate::db::repos::combosRepo::get_combo_by_name(db, &model).await?.is_some() {
        return Ok(ModelInfo {
            provider: None,
            model: Some(model),
        });
    }
    let aliases = crate::db::repos::aliasRepo::get_model_aliases(db).await?;
    let info = get_model_info_core(model_str, &aliases);
    Ok(fallback_to_claude_oauth(db, info).await?)
}

/// `fallbackToClaudeOAuth(info)`: anthropic tanpa connection aktif -> claude
/// bila ada connection claude aktif.
async fn fallback_to_claude_oauth(db: &DbPool, info: ModelInfo) -> Result<ModelInfo> {
    if info.provider.as_deref() != Some("anthropic") {
        return Ok(info);
    }
    let has_active = |provider: &'static str| {
        let filter = serde_json::json!({ "provider": provider, "isActive": true });
        async move {
            crate::db::repos::connectionsRepo::get_provider_connections(db, &filter)
                .await
                .map(|v| !v.is_empty())
        }
    };
    if has_active("anthropic").await? {
        return Ok(info);
    }
    if !has_active("claude").await? {
        return Ok(info);
    }
    Ok(ModelInfo {
        provider: Some("claude".to_string()),
        ..info
    })
}

/// `getComboModels(modelStr)`: null bila mengandung "/" atau bukan combo.
pub async fn get_combo_models(db: &DbPool, model_str: &str) -> Result<Option<Vec<String>>> {
    if model_str.contains('/') {
        return Ok(None);
    }
    let Some(combo) = crate::db::repos::combosRepo::get_combo_by_name(db, model_str).await? else {
        return Ok(None);
    };
    let models: Vec<String> = combo
        .get("models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if models.is_empty() {
        Ok(None)
    } else {
        Ok(Some(models))
    }
}

pub fn module_name() -> &'static str {
    "src/sse/services/model.js"
}
