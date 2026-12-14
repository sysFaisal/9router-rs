//! Port 1:1 dari 9router `src/lib/grokBuildConfig.js` (247 baris).
//!
//! Mapping nama: `parseGrokBuildConfig -> parse_grok_build_config`,
//! `applyGrokBuildConfig -> apply_grok_build_config`,
//! `resetGrokBuildConfig -> reset_grok_build_config`,
//! `getGrokSubagentSlot -> get_grok_subagent_slot`.
//! Konstanta: `GROK_MAIN_MODEL_SLOT`, `GROK_BUILTIN_DEFAULT`,
//! `GROK_SUBAGENT_TYPES` sama persis.
//!
//! ponytail: JS memakai RegExp untuk section/field TOML. Di Rust regex
//! tidak tersedia (tidak ada di Cargo.toml) — pola yang sama diimplementasikan
//! manual (cari `[section]`, badan section = semua baris sampai `[` berikutnya,
//! field `key = "value"` / angka pertama di badan). Perilaku input yang diuji
//! JS identik; perbedaan hanya pada TOML rusak ekstrem di luar pola asal.
//! Upgrade path: ganti helper manual dengan crate `regex` bila koordinator
//! menambahkannya (pola sectionRegExp/fieldRegExp persis).

#![allow(dead_code)]

use serde_json::{json, Map, Value};

pub const GROK_MAIN_MODEL_SLOT: &str = "9router";
pub const GROK_BUILTIN_DEFAULT: &str = "grok-build";
pub const GROK_SUBAGENT_TYPES: &[&str] = &["general-purpose", "explore", "plan"];

const UNSET_SENTINEL: &str = "__9router_unset__";
const MODELS_SECTION: &str = "models";
const SUBAGENT_MODELS_SECTION: &str = "subagents.models";

fn toml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

fn model_slot(typ: &str) -> String {
    format!("{GROK_MAIN_MODEL_SLOT}-{typ}")
}

/// Badan section `[section]` + panjang penuh match (header + badan),
/// meniru `sectionRegExp`: `^\[section\][ \t]*\r?\n((?:(?!\[)[^\r\n]*\r?\n?)*)`.
/// Mengembalikan (mulai match, panjang match, badan).
fn section_match(toml: &str, section: &str) -> Option<(usize, usize, String)> {
    let needle = format!("[{section}]");
    // JS regex "m": ^ hanya cocok di awal string atau setelah \n.
    let mut search_from = 0usize;
    while let Some(rel) = toml[search_from..].find(&needle) {
        let start = search_from + rel;
        let at_line_start = start == 0 || toml.as_bytes()[start - 1] == b'\n';
        if !at_line_start {
            search_from = start + needle.len();
            continue;
        }
        let mut i = start + needle.len();
        // [ \t]* lalu \r?\n — JS regex mensyaratkan newline setelah header.
        let bytes = toml.as_bytes();
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'\r' {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'\n' {
            // pola JS butuh \n setelah header; tanpa itu bukan match
            search_from = start + needle.len();
            continue;
        }
        i += 1;
        let body_start = i;
        // Badan: baris-baris yang TIDAK diawali '['.
        let mut body_end = toml.len();
        let mut p = body_start;
        while p < toml.len() {
            let line_end = toml[p..].find('\n').map(|x| p + x + 1).unwrap_or(toml.len());
            let line = &toml[p..line_end];
            if line.starts_with('[') {
                body_end = p;
                break;
            }
            p = line_end;
            if p >= toml.len() {
                body_end = toml.len();
                break;
            }
        }
        return Some((start, body_end - start, toml[body_start..body_end].to_string()));
    }
    None
}

/// `getSectionField`: `^[ \t]*key[ \t]*=[ \t]*"([^"]*)"` mode m di badan section.
fn get_section_field(toml: &str, section: &str, key: &str) -> Option<String> {
    let (_, _, body) = section_match(toml, section)?;
    find_string_field(&body, key)
}

fn find_string_field(body: &str, key: &str) -> Option<String> {
    for line in body.lines() {
        let t = line.trim_start_matches([' ', '\t']);
        let Some(rest) = t.strip_prefix(key) else { continue };
        let rest = rest.trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix('"') else { continue };
        let Some(end) = rest.find('"') else { continue };
        return Some(rest[..end].to_string());
    }
    None
}

/// `getSectionNumber`: `^[ \t]*key[ \t]*=[ \t]*([0-9]+(?:\.[0-9]+)?)`.
fn get_section_number(toml: &str, section: &str, key: &str) -> Option<f64> {
    let (_, _, body) = section_match(toml, section)?;
    for line in body.lines() {
        let t = line.trim_start_matches([' ', '\t']);
        let Some(rest) = t.strip_prefix(key) else { continue };
        let rest = rest.trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start_matches([' ', '\t']);
        let num: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if num.is_empty() {
            return None;
        }
        // JS Number(field[1]) — pola regex hanya menangkap digit[/.digit]
        if let Ok(v) = num.parse::<f64>() {
            if v.is_finite() {
                return Some(v);
            }
        }
        return None;
    }
    None
}

/// `setSectionField` asal.
fn set_section_field(toml: &str, section: &str, key: &str, value: &str) -> String {
    let line = format!("{key} = {}", toml_string(value));
    match section_match(toml, section) {
        None => {
            let prefix = if !toml.is_empty() && !toml.ends_with('\n') {
                format!("{toml}\n")
            } else {
                toml.to_string()
            };
            format!("{prefix}\n[{section}]\n{line}\n")
        }
        Some((start, len, body)) => {
            let field = replace_string_field_line(&body, key, &line);
            let next_body = match field {
                Some(b) => b,
                None => format!("{line}\n{body}"),
            };
            let mut out = String::with_capacity(toml.len() + line.len() + 8);
            out.push_str(&toml[..start]);
            out.push_str(&format!("[{section}]\n"));
            out.push_str(&next_body);
            out.push_str(&toml[start + len..]);
            out
        }
    }
}

/// Ganti baris `key = "..."` pertama (prefix whitespace dipertahankan pola JS:
/// regex mencakup `[ \t]*` di awal — JS mengganti termasuk whitespace itu
/// dengan `line` polos). Mengembalikan None bila field tidak ada.
fn replace_string_field_line(body: &str, key: &str, line: &str) -> Option<String> {
    let mut out = String::new();
    let mut replaced = false;
    for part in body.split_inclusive('\n') {
        if !replaced {
            let t = part.trim_start_matches([' ', '\t']);
            let is_field = t
                .strip_prefix(key)
                .map(|r| {
                    let r = r.trim_start_matches([' ', '\t']);
                    r.strip_prefix('=')
                        .map(|r2| {
                            let r2 = r2.trim_start_matches([' ', '\t']);
                            r2.starts_with('"') && r2[1..].contains('"')
                        })
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            if is_field {
                let had_nl = part.ends_with('\n');
                out.push_str(line);
                if had_nl {
                    out.push('\n');
                }
                replaced = true;
                continue;
            }
        }
        out.push_str(part);
    }
    if replaced { Some(out) } else { None }
}

/// `deleteSectionField` asal.
fn delete_section_field(toml: &str, section: &str, key: &str) -> String {
    let Some((start, len, body)) = section_match(toml, section) else {
        return toml.to_string();
    };
    let next_body: String = body
        .split_inclusive('\n')
        .filter(|part| {
            let t = part.trim_start_matches([' ', '\t']);
            !t.strip_prefix(key)
                .map(|r| r.trim_start_matches([' ', '\t']).starts_with('='))
                .unwrap_or(false)
        })
        .collect();
    if next_body.trim().is_empty() {
        let mut out = String::with_capacity(toml.len());
        out.push_str(&toml[..start]);
        out.push_str(&toml[start + len..]);
        return collapse_blank_lines(&out);
    }
    let mut out = String::with_capacity(toml.len());
    out.push_str(&toml[..start]);
    out.push_str(&format!("[{section}]\n"));
    out.push_str(&next_body);
    out.push_str(&toml[start + len..]);
    out
}

fn collapse_blank_lines(s: &str) -> String {
    // JS: .replace(/\n{3,}/g, "\n\n")
    let mut out = String::with_capacity(s.len());
    let mut run = 0usize;
    for c in s.chars() {
        if c == '\n' {
            run += 1;
            if run <= 2 {
                out.push(c);
            }
        } else {
            run = 0;
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct ParsedModelSection {
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub name: Option<String>,
    pub api_key: Option<String>,
    pub api_backend: Option<String>,
    pub context_window: Option<f64>,
    pub raw: String,
}

fn parse_model_section(toml: &str, slot: &str) -> Option<ParsedModelSection> {
    let section = format!("model.{slot}");
    let (_, _, body) = section_match(toml, &section)?;
    let context_window = get_section_number(toml, &section, "context_window");
    Some(ParsedModelSection {
        model: get_section_field(toml, &section, "model"),
        base_url: get_section_field(toml, &section, "base_url"),
        name: get_section_field(toml, &section, "name"),
        api_key: get_section_field(toml, &section, "api_key"),
        api_backend: get_section_field(toml, &section, "api_backend"),
        context_window: match context_window {
            Some(v) if v > 0.0 => Some(v),
            _ => None,
        },
        raw: body,
    })
}

pub struct ModelSectionConfig {
    pub slot: String,
    pub model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub context_window: Option<f64>,
    pub name: String,
}

fn build_model_section(cfg: &ModelSectionConfig) -> String {
    let mut lines = vec![
        format!("[model.{}]", cfg.slot),
        format!("model = {}", toml_string(&cfg.model)),
        format!("base_url = {}", toml_string(&cfg.base_url)),
        format!("name = {}", toml_string(&cfg.name)),
        format!("description = {}", toml_string("Routed via 9Router gateway")),
        "api_backend = \"chat_completions\"".to_string(),
    ];
    if let Some(k) = &cfg.api_key {
        if !k.is_empty() {
            lines.push(format!("api_key = {}", toml_string(k)));
        }
    }
    if let Some(cw) = cfg.context_window {
        if cw.is_finite() && cw > 0.0 {
            lines.push(format!("context_window = {}", cw.floor() as i64));
        }
    }
    format!("{}\n", lines.join("\n"))
}

fn upsert_model_section(toml: &str, cfg: &ModelSectionConfig) -> String {
    let section = format!("model.{}", cfg.slot);
    let built = build_model_section(cfg);
    match section_match(toml, &section) {
        Some((start, len, _)) => {
            let mut out = String::with_capacity(toml.len() + built.len());
            out.push_str(&toml[..start]);
            out.push_str(&built);
            out.push_str(&toml[start + len..]);
            out
        }
        None => {
            let prefix = if !toml.is_empty() && !toml.ends_with('\n') {
                format!("{toml}\n")
            } else {
                toml.to_string()
            };
            format!("{prefix}\n{built}")
        }
    }
}

fn remove_model_section(toml: &str, slot: &str) -> String {
    let section = format!("model.{slot}");
    let out = match section_match(toml, &section) {
        Some((start, len, _)) => {
            let mut s = String::with_capacity(toml.len());
            s.push_str(&toml[..start]);
            s.push_str(&toml[start + len..]);
            s
        }
        None => toml.to_string(),
    };
    collapse_blank_lines(&out)
}

fn insert_marker(toml: &str, marker: &str) -> String {
    let section = format!("model.{GROK_MAIN_MODEL_SLOT}");
    match section_match(toml, &section) {
        Some((start, _, _)) => {
            let mut out = String::with_capacity(toml.len() + marker.len());
            out.push_str(&toml[..start]);
            out.push_str(marker);
            out.push_str(&toml[start..]);
            out
        }
        None => {
            let prefix = if !toml.is_empty() && !toml.ends_with('\n') {
                format!("{toml}\n")
            } else {
                toml.to_string()
            };
            format!("{prefix}{marker}")
        }
    }
}

fn prev_default_match(toml: &str) -> Option<(usize, usize, String)> {
    // /^# 9router-prev-default = "([^"]*)"[ \t]*\r?\n?/m
    let needle = "# 9router-prev-default = \"";
    let mut search_from = 0usize;
    while let Some(rel) = toml[search_from..].find(needle) {
        let start = search_from + rel;
        let at_line_start = start == 0 || toml.as_bytes()[start - 1] == b'\n';
        if !at_line_start {
            search_from = start + needle.len();
            continue;
        }
        let val_start = start + needle.len();
        let Some(q) = toml[val_start..].find('"') else { return None };
        let val_end = val_start + q;
        let mut i = val_end + 1;
        let bytes = toml.as_bytes();
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'\r' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'\n' {
            i += 1;
        }
        return Some((start, i - start, toml[val_start..val_end].to_string()));
    }
    None
}

fn prev_subagent_match(toml: &str, typ: &str) -> Option<(usize, usize, String)> {
    let needle = format!("# 9router-prev-subagent-{typ} = \"");
    let mut search_from = 0usize;
    while let Some(rel) = toml[search_from..].find(&needle) {
        let start = search_from + rel;
        let at_line_start = start == 0 || toml.as_bytes()[start - 1] == b'\n';
        if !at_line_start {
            search_from = start + needle.len();
            continue;
        }
        let val_start = start + needle.len();
        let Some(q) = toml[val_start..].find('"') else { return None };
        let val_end = val_start + q;
        let mut i = val_end + 1;
        let bytes = toml.as_bytes();
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'\r' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'\n' {
            i += 1;
        }
        return Some((start, i - start, toml[val_start..val_end].to_string()));
    }
    None
}

fn remember_previous_default(toml: &str) -> String {
    if prev_default_match(toml).is_some() {
        return toml.to_string();
    }
    let current = get_section_field(toml, MODELS_SECTION, "default");
    match current {
        Some(c) if !c.is_empty() && c != GROK_MAIN_MODEL_SLOT => {
            insert_marker(toml, &format!("# 9router-prev-default = {}\n", toml_string(&c)))
        }
        _ => toml.to_string(),
    }
}

fn restore_previous_default(toml: &str) -> String {
    let previous = prev_default_match(toml)
        .map(|(_, _, v)| v)
        .unwrap_or_else(|| GROK_BUILTIN_DEFAULT.to_string());
    let mut next = match prev_default_match(toml) {
        Some((start, len, _)) => {
            let mut s = String::with_capacity(toml.len());
            s.push_str(&toml[..start]);
            s.push_str(&toml[start + len..]);
            s
        }
        None => toml.to_string(),
    };
    if get_section_field(&next, MODELS_SECTION, "default").as_deref() == Some(GROK_MAIN_MODEL_SLOT) {
        next = set_section_field(&next, MODELS_SECTION, "default", &previous);
    }
    next
}

fn remember_previous_subagent(toml: &str, typ: &str) -> String {
    if prev_subagent_match(toml, typ).is_some() {
        return toml.to_string();
    }
    let current = get_section_field(toml, SUBAGENT_MODELS_SECTION, typ);
    let previous = current.unwrap_or_else(|| UNSET_SENTINEL.to_string());
    insert_marker(
        toml,
        &format!("# 9router-prev-subagent-{typ} = {}\n", toml_string(&previous)),
    )
}

fn restore_previous_subagent(toml: &str, typ: &str) -> String {
    let previous = prev_subagent_match(toml, typ)
        .map(|(_, _, v)| v)
        .unwrap_or_else(|| UNSET_SENTINEL.to_string());
    let mut next = match prev_subagent_match(toml, typ) {
        Some((start, len, _)) => {
            let mut s = String::with_capacity(toml.len());
            s.push_str(&toml[..start]);
            s.push_str(&toml[start + len..]);
            s
        }
        None => toml.to_string(),
    };
    if get_section_field(&next, SUBAGENT_MODELS_SECTION, typ).as_deref() != Some(model_slot(typ).as_str()) {
        return next;
    }
    if previous == UNSET_SENTINEL {
        return delete_section_field(&next, SUBAGENT_MODELS_SECTION, typ);
    }
    set_section_field(&next, SUBAGENT_MODELS_SECTION, typ, &previous)
}

#[derive(Debug)]
pub struct ParsedGrokConfig {
    pub model: Option<ParsedModelSection>,
    pub default: Option<String>,
    /// type -> parsed section (None bila mapping bukan slot type itu)
    pub subagent_models: Vec<(&'static str, Option<ParsedModelSection>)>,
    /// type -> mapping mentah (`subagents.models` field)
    pub subagent_mappings: Vec<(&'static str, Option<String>)>,
}

/// `parseGrokBuildConfig(toml)` asal.
pub fn parse_grok_build_config(toml: &str) -> ParsedGrokConfig {
    let mut subagent_models: Vec<(&'static str, Option<ParsedModelSection>)> = Vec::new();
    let mut subagent_mappings: Vec<(&'static str, Option<String>)> = Vec::new();
    for typ in GROK_SUBAGENT_TYPES {
        let mapping = get_section_field(toml, SUBAGENT_MODELS_SECTION, typ);
        subagent_mappings.push((typ, mapping.clone()));
        let parsed = match &mapping {
            Some(m) if *m == model_slot(typ) => parse_model_section(toml, m),
            _ => None,
        };
        subagent_models.push((typ, parsed));
    }
    ParsedGrokConfig {
        model: parse_model_section(toml, GROK_MAIN_MODEL_SLOT),
        default: get_section_field(toml, MODELS_SECTION, "default"),
        subagent_models,
        subagent_mappings,
    }
}

#[derive(Debug, Clone)]
pub struct SubagentModelSelection {
    pub model: Option<String>,
    pub context_window: Option<f64>,
}

/// Argumen `applyGrokBuildConfig`. `subagent_models = None` meniru
/// `subagentModels === undefined` asal (subagent config tidak disentuh).
pub struct ApplyGrokConfig {
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub context_window: Option<f64>,
    pub subagent_models: Option<Vec<(&'static str, Option<SubagentModelSelection>)>>,
}

/// `applyGrokBuildConfig(toml, {...})` asal.
pub fn apply_grok_build_config(toml: &str, cfg: &ApplyGrokConfig) -> String {
    let mut next = remember_previous_default(toml);
    next = upsert_model_section(
        &next,
        &ModelSectionConfig {
            slot: GROK_MAIN_MODEL_SLOT.to_string(),
            model: cfg.model.clone(),
            base_url: cfg.base_url.clone(),
            api_key: cfg.api_key.clone(),
            context_window: cfg.context_window,
            name: "9Router".to_string(),
        },
    );
    next = set_section_field(&next, MODELS_SECTION, "default", GROK_MAIN_MODEL_SLOT);

    if let Some(subagents) = &cfg.subagent_models {
        for typ in GROK_SUBAGENT_TYPES {
            let selected = subagents.iter().find(|(t, _)| t == typ).and_then(|(_, s)| s.clone());
            let slot = model_slot(typ);
            match selected.and_then(|s| s.model.filter(|m| !m.is_empty())) {
                Some(model) => {
                    let sel = subagents.iter().find(|(t, _)| t == typ).and_then(|(_, s)| s.clone()).unwrap();
                    next = remember_previous_subagent(&next, typ);
                    next = upsert_model_section(
                        &next,
                        &ModelSectionConfig {
                            slot: slot.clone(),
                            model,
                            base_url: cfg.base_url.clone(),
                            api_key: cfg.api_key.clone(),
                            context_window: sel.context_window,
                            name: format!("9Router {typ}"),
                        },
                    );
                    next = set_section_field(&next, SUBAGENT_MODELS_SECTION, typ, &slot);
                }
                None => {
                    next = restore_previous_subagent(&next, typ);
                    next = remove_model_section(&next, &slot);
                }
            }
        }
    }

    next
}

/// `resetGrokBuildConfig(toml)` asal.
pub fn reset_grok_build_config(toml: &str) -> String {
    let mut next = toml.to_string();
    for typ in GROK_SUBAGENT_TYPES {
        next = restore_previous_subagent(&next, typ);
        next = remove_model_section(&next, &model_slot(typ));
    }
    next = remove_model_section(&next, GROK_MAIN_MODEL_SLOT);
    next = restore_previous_default(&next);
    collapse_blank_lines(&next)
}

/// `getGrokSubagentSlot(type)`.
pub fn get_grok_subagent_slot(typ: &str) -> Option<String> {
    if GROK_SUBAGENT_TYPES.contains(&typ) {
        Some(model_slot(typ))
    } else {
        None
    }
}

pub fn to_json(parsed: &ParsedGrokConfig) -> Value {
    let section_json = |s: &Option<ParsedModelSection>| -> Value {
        match s {
            None => Value::Null,
            Some(p) => json!({
                "model": p.model,
                "base_url": p.base_url,
                "name": p.name,
                "api_key": p.api_key,
                "api_backend": p.api_backend,
                "context_window": p.context_window,
                "raw": p.raw,
            }),
        }
    };
    let mut subagent_models = Map::new();
    for (typ, s) in &parsed.subagent_models {
        subagent_models.insert(typ.to_string(), section_json(s));
    }
    let mut subagent_mappings = Map::new();
    for (typ, m) in &parsed.subagent_mappings {
        subagent_mappings.insert(typ.to_string(), m.clone().map(Value::String).unwrap_or(Value::Null));
    }
    json!({
        "model": section_json(&parsed.model),
        "default": parsed.default,
        "subagentModels": subagent_models,
        "subagentMappings": subagent_mappings,
    })
}

pub fn module_name() -> &'static str {
    "src/lib/grokBuildConfig.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "[models]\ndefault = \"grok-build\"\n";

    #[test]
    fn apply_and_parse_roundtrip() {
        let next = apply_grok_build_config(
            BASE,
            &ApplyGrokConfig {
                base_url: "http://localhost:20128/v1".into(),
                api_key: Some("sk-test".into()),
                model: "cc/claude-sonnet-5".into(),
                context_window: Some(200000.0),
                subagent_models: None,
            },
        );
        let parsed = parse_grok_build_config(&next);
        assert_eq!(parsed.model.as_ref().unwrap().model.as_deref(), Some("cc/claude-sonnet-5"));
        assert_eq!(parsed.model.as_ref().unwrap().base_url.as_deref(), Some("http://localhost:20128/v1"));
        assert_eq!(parsed.model.as_ref().unwrap().api_key.as_deref(), Some("sk-test"));
        assert_eq!(parsed.model.as_ref().unwrap().context_window, Some(200000.0));
        assert_eq!(parsed.default.as_deref(), Some("9router"));
        assert!(next.contains("# 9router-prev-default = \"grok-build\""));
    }

    #[test]
    fn reset_restores_previous_default() {
        let applied = apply_grok_build_config(
            BASE,
            &ApplyGrokConfig {
                base_url: "http://localhost:20128/v1".into(),
                api_key: None,
                model: "m1".into(),
                context_window: None,
                subagent_models: None,
            },
        );
        let reset = reset_grok_build_config(&applied);
        let parsed = parse_grok_build_config(&reset);
        assert!(parsed.model.is_none());
        assert_eq!(parsed.default.as_deref(), Some("grok-build"));
        assert!(!reset.contains("[model.9router]"));
    }

    #[test]
    fn subagent_apply_then_clear() {
        let with_sub = apply_grok_build_config(
            BASE,
            &ApplyGrokConfig {
                base_url: "http://x/v1".into(),
                api_key: None,
                model: "main-model".into(),
                context_window: None,
                subagent_models: Some(vec![(
                    "explore",
                    Some(SubagentModelSelection { model: Some("sub-model".into()), context_window: None }),
                )]),
            },
        );
        let parsed = parse_grok_build_config(&with_sub);
        let explore = parsed.subagent_models.iter().find(|(t, _)| *t == "explore").unwrap();
        assert_eq!(explore.1.as_ref().unwrap().model.as_deref(), Some("sub-model"));
        assert_eq!(get_grok_subagent_slot("explore").as_deref(), Some("9router-explore"));
        assert_eq!(get_grok_subagent_slot("bogus"), None);

        let cleared = apply_grok_build_config(
            &with_sub,
            &ApplyGrokConfig {
                base_url: "http://x/v1".into(),
                api_key: None,
                model: "main-model".into(),
                context_window: None,
                subagent_models: Some(vec![]),
            },
        );
        let parsed2 = parse_grok_build_config(&cleared);
        let explore2 = parsed2.subagent_models.iter().find(|(t, _)| *t == "explore").unwrap();
        assert!(explore2.1.is_none());
        assert!(!cleared.contains("[model.9router-explore]"));
    }

    #[test]
    fn empty_toml_apply() {
        let next = apply_grok_build_config(
            "",
            &ApplyGrokConfig {
                base_url: "http://x/v1".into(),
                api_key: None,
                model: "m".into(),
                context_window: None,
                subagent_models: None,
            },
        );
        assert!(next.contains("[model.9router]"));
        assert!(next.contains("[models]"));
        assert_eq!(parse_grok_build_config(&next).default.as_deref(), Some("9router"));
    }
}
