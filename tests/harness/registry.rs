//! Registry invariants — rewrite of the checks behind
//! 9router `tests/__baseline__/verify-providers.mjs` + `verify-alias.mjs`,
//! applied to the mirrored registry data (fixture extracted from
//! `open-sse/providers/registry/*.js` in 9router by `gen-registry-fixture.mjs`).
//!
//! The Rust registry files under `open-sse/providers/registry/*.rs` are still
//! `ponytail:` stubs (`module_name()` only), so these tests assert the
//! invariants on the source data the port must reproduce. When a registry
//! file is filled in, point `load()` at the Rust data instead; the
//! assertions below must not change.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct ModelEntry {
    /// `None` only for entries the extractor could not resolve: grok-cli
    /// index 0 (`id: GROK_CLI_MODEL`, a non-literal constant) and codex
    /// index 35 (artifact at the end of the `models` block in codex.js).
    pub id: Option<String>,
    /// Model lane (`kind` in the source entry); absent = default chat lane.
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RegistryEntry {
    pub file: String,
    pub id: String,
    pub alias: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    /// `None` = the source entry declares no `models` field at all
    /// (key absent in PROVIDER_MODELS); `Some(vec![])` = present but empty.
    pub models: Option<Vec<ModelEntry>>,
    #[serde(default)]
    pub service_kinds: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RegistryFixture {
    count: usize,
    entries: Vec<RegistryEntry>,
}

pub fn load() -> Vec<RegistryEntry> {
    let raw = include_str!("fixtures/registry.json");
    let fx: RegistryFixture =
        serde_json::from_str(raw).expect("fixtures/registry.json must parse");
    assert_eq!(fx.entries.len(), fx.count, "fixture count mismatch");
    fx.entries
}

/// Provider ids that legitimately have no static model list: they rely on a
/// `modelsFetcher` (remote discovery) instead of a static `models` array.
/// `empty_models_allowed` in the test below only applies to entries whose
/// `models` field is *absent*; an explicitly empty list is always a bug.
const NO_STATIC_MODELS_KINDS: &[&str] = &[
    "webSearch", "tts", "stt", "embedding", "image", "music", "video",
];

#[test]
fn registry_file_count_matches_source() {
    let entries = load();
    // 154 registry files in 9router (155 incl. index.js) — the 9router-rs mirror
    // has the same 155 stems, so the count must hold until a provider is
    // deliberately added/removed (update this constant with the change).
    assert_eq!(entries.len(), 154);
}

#[test]
fn provider_ids_are_unique_and_nonempty() {
    let entries = load();
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for e in &entries {
        assert!(!e.id.trim().is_empty(), "empty provider id in {}", e.file);
        if let Some(prev) = seen.insert(&e.id, &e.file) {
            panic!("duplicate provider id {:?} ({} and {})", e.id, prev, e.file);
        }
    }
}

#[test]
fn provider_aliases_are_unique_when_present() {
    let entries = load();
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for e in &entries {
        if let Some(alias) = &e.alias {
            assert!(
                !alias.trim().is_empty(),
                "empty alias for {} in {}",
                e.id,
                e.file
            );
            if let Some(prev) = seen.insert(alias, &e.file) {
                panic!("duplicate alias {:?} ({} and {})", alias, prev, e.file);
            }
        }
    }
}

#[test]
fn alias_does_not_collide_with_another_providers_id() {
    let entries = load();
    // Upstream finding (kept visible, not silently "fixed"): `mimo-free`
    // declares alias "mmf" while a separate hidden provider has id "mmf".
    // Both are `hidden: true` in 9router, so routing never resolves them.
    // The collision is only a bug when at least one side is visible.
    const KNOWN_HIDDEN_COLLISIONS: &[(&str, &str)] = &[("mimo-free", "mmf")];
    let visible_ids: HashSet<&str> = entries
        .iter()
        .filter(|e| !e.hidden)
        .map(|e| e.id.as_str())
        .collect();
    for e in &entries {
        if e.hidden {
            continue;
        }
        if let Some(alias) = &e.alias {
            if alias == &e.id {
                continue;
            }
            if KNOWN_HIDDEN_COLLISIONS.contains(&(e.id.as_str(), alias.as_str())) {
                continue;
            }
            assert!(
                !visible_ids.contains(alias.as_str()),
                "alias {:?} of {} collides with visible provider id of another entry",
                alias,
                e.id
            );
        }
    }
}

#[test]
fn inference_providers_have_nonempty_models() {
    let entries = load();
    // Aggregators fetch models remotely instead of shipping a static list;...
    // ponytail: vercel-ai-gateway is the one `llm` entry without a static
    // `models` array in 9router upstream (remote discovery). Keep this
    // explicit allowlist so a *new* llm provider without models still fails.
    const REMOTE_MODEL_PROVIDERS: &[&str] = &["vercel-ai-gateway"];
    for e in &entries {
        if !e.service_kinds.iter().any(|k| k == "llm") {
            continue;
        }
        if REMOTE_MODEL_PROVIDERS.contains(&e.id.as_str()) {
            continue;
        }
        match &e.models {
            Some(models) => assert!(
                !models.is_empty(),
                "llm provider {} declares an empty models list",
                e.id
            ),
            None => panic!(
                "llm provider {} has no models field (use modelsFetcher or add models)",
                e.id
            ),
        }
    }
}

#[test]
fn declared_model_lists_have_no_duplicate_ids() {
    // Upstream finding (kept visible, not silently "fixed"): `gemini`
    // declares e.g. `gemini-2.5-pro` twice — once as a chat model and once
    // with kind:"stt". Same-id-different-lane is intentional upstream, so
    // duplicates are only a bug within the same (id, kind) lane.
    let entries = load();
    for e in &entries {
        if let Some(models) = &e.models {
            let mut seen: HashSet<(&str, Option<&str>)> = HashSet::new();
            for m in models {
                // Unresolved ids (grok-cli `GROK_CLI_MODEL`, codex index 35
                // extractor artifact) cannot be checked; skip, do not fake.
                let Some(id) = m.id.as_deref() else { continue };
                assert!(!id.trim().is_empty(), "empty model id in {}", e.id);
                assert!(
                    seen.insert((id, m.kind.as_deref())),
                    "duplicate model id {:?} (kind {:?}) in provider {}",
                    id,
                    m.kind,
                    e.id
                );
            }
        }
    }
}

#[test]
fn non_llm_providers_without_models_are_media_or_search_only() {
    // A missing `models` field is only acceptable for non-inference kinds
    // (search/tts/stt/embedding/image/...). An llm entry missing models is
    // already covered above; this guards the inverse drift.
    let entries = load();
    for e in &entries {
        if e.models.is_none() && e.service_kinds.iter().any(|k| k == "llm") {
            panic!(
                "provider {} is llm but declares no models field",
                e.id
            );
        }
        if e.models.is_none() {
            let only_allowed = e
                .service_kinds
                .iter()
                .all(|k| NO_STATIC_MODELS_KINDS.contains(&k.as_str()));
            assert!(
                only_allowed,
                "provider {} has no models field and kinds {:?} are not all media/search",
                e.id,
                e.service_kinds
            );
        }
    }
}
