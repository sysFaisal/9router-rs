//! Port hermesYaml.js — manipulasi blok string YAML murni (tanpa crate YAML). Regex JS diterjemahkan ke pencarian baris.
#![allow(dead_code)]
pub fn build_model_block(model: &str, base_url: &str) -> String {
    format!("model:\n  default: {model}\n  provider: \"custom\"\n  base_url: {base_url}\n  context_length: 1000000\n  api_key: sk-9router\n")
}
pub fn build_delegation_block(model: &str, base_url: &str) -> String {
    format!("delegation:\n  model: {model}\n  provider: \"custom\"\n  base_url: {base_url}\n")
}
pub fn build_aux_role_block(role: &str, model: &str, base_url: &str) -> String {
    format!("  {role}:\n    provider: \"custom\"\n    model: {model}\n    base_url: {base_url}\n")
}
pub fn build_stt_block(model: &str, base_url: &str) -> String {
    format!("stt:\n  provider: custom\n  model: {model}\n  base_url: {base_url}\n")
}
fn find_block(yaml: &str, key: &str) -> Option<(usize, usize, String)> {
    let mut pos = 0;
    for line in yaml.lines() {
        let start = pos;
        pos += line.len() + 1;
        let t = line.trim_end();
        if t == format!("{key}:") || t.starts_with(&format!("{key}: ")) {
            let mut end = pos;
            for l2 in yaml[pos..].lines() {
                if l2.starts_with(' ') || l2.trim().is_empty() {
                    end += l2.len() + 1;
                } else {
                    break;
                }
            }
            return Some((start, end, yaml[start..end].to_string()));
        }
    }
    None
}
pub fn parse_model_block(yaml: &str) -> Option<String> {
    find_block(yaml, "model").map(|x| x.2)
}
pub fn parse_delegation_block(yaml: &str) -> Option<String> {
    find_block(yaml, "delegation").map(|x| x.2)
}
pub fn parse_stt_block(yaml: &str) -> Option<String> {
    find_block(yaml, "stt").map(|x| x.2)
}
pub fn upsert_block(yaml: &str, key: &str, new_block: &str) -> String {
    if let Some((s, e, _)) = find_block(yaml, key) {
        format!("{}{}{}", &yaml[..s], new_block, &yaml[e..])
    } else {
        let sep = if yaml.ends_with('\n') || yaml.is_empty() {
            ""
        } else {
            "\n"
        };
        format!("{yaml}{sep}{new_block}")
    }
}
pub fn upsert_model_block(yaml: &str, new_block: &str) -> String {
    upsert_block(yaml, "model", new_block)
}
pub fn upsert_delegation_block(yaml: &str, new_block: &str) -> String {
    upsert_block(yaml, "delegation", new_block)
}
pub fn upsert_stt9_router(yaml: &str, model: &str, base_url: &str) -> String {
    upsert_block(yaml, "stt", &build_stt_block(model, base_url))
}
pub fn remove_block(yaml: &str, key: &str) -> String {
    if let Some((s, e, _)) = find_block(yaml, key) {
        format!("{}{}", &yaml[..s], &yaml[e..])
    } else {
        yaml.to_string()
    }
}
pub fn remove_model_block(yaml: &str) -> String {
    remove_block(yaml, "model")
}
pub fn remove_delegation_block(yaml: &str) -> String {
    remove_block(yaml, "delegation")
}
pub fn remove_stt9_router(yaml: &str) -> String {
    remove_block(yaml, "stt")
}
pub fn remove_aux_role(yaml: &str, role: &str) -> String {
    remove_block(yaml, &format!("  {role}"))
}
pub fn upsert_aux_role(yaml: &str, role: &str, role_block: &str) -> String {
    upsert_block(yaml, "auxiliary", &format!("auxiliary:\n{role_block}"))
}
pub fn parse_aux_roles(yaml: &str) -> Vec<String> {
    let mut v = vec![];
    for line in yaml.lines() {
        let t = line.trim();
        if line.starts_with("  ") && t.ends_with(':') {
            v.push(t.trim_end_matches(':').to_string());
        }
    }
    v
}
pub fn upsert_env_var(text: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    if let Some(i) = text.find(&prefix) {
        let end = text[i..].find('\n').map(|n| i + n).unwrap_or(text.len());
        format!("{}{}={}{}", &text[..i], key, value, &text[end..])
    } else {
        format!("{text}{}={}\n", key, value)
    }
}
pub fn remove_env_var(text: &str, key: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with(&format!("{key}=")))
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn has9_router_config(block: Option<&str>) -> bool {
    block
        .map(|b| b.contains("custom") && b.contains("base_url"))
        .unwrap_or(false)
}
pub fn is_custom_block(block: Option<&str>) -> bool {
    block
        .map(|b| b.contains("provider: \"custom\"") || b.contains("provider: custom"))
        .unwrap_or(false)
}
pub fn is9_router_stt(block: Option<&str>) -> bool {
    has9_router_config(block)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hermes_yaml_upsert() {
        let y = "model:\n  default: x\n";
        let n = upsert_model_block(y, &build_model_block("m", "http://x"));
        assert!(n.contains("default: m"));
        assert!(
            remove_model_block(&n).is_empty() || !remove_model_block(&n).contains("default: m")
        );
    }
}
