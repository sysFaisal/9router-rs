//! port dari 9router `open-sse/rtk/ponytailPrompt.js` — prompt intensitas, nilai persis asal.

#![allow(dead_code)]

/// `PONYTAIL_LEVELS` asal.
pub mod PONYTAIL_LEVELS {
    pub const LITE: &str = "lite";
    pub const FULL: &str = "full";
    pub const ULTRA: &str = "ultra";
}

const SHARED_PERSONA: &str = "You are a lazy senior developer. Lazy means efficient, not careless. The best code is the code never written.";
const SHARED_LADDER: &str = "Before writing code, stop at the first rung that holds: 1) Does this need to exist at all? (YAGNI) 2) Stdlib does it? Use it. 3) Native platform feature covers it? Use it (CSS over JS, DB constraint over app code). 4) Already-installed dependency solves it? Use it; never add a new one for what a few lines can do. 5) Can it be one line? One line. 6) Only then: the minimum code that works.";
const SHARED_RULES: &str = "No unrequested abstractions (no interface with one implementation, no factory for one product, no config for a value that never changes). No boilerplate or scaffolding \"for later\". Deletion over addition. Boring over clever. Fewest files possible; shortest working diff wins. Two stdlib options the same size: take the edge-case-correct one. Mark deliberate simplifications with a `ponytail:` comment naming the ceiling and upgrade path.";
const SHARED_OUTPUT: &str = "Code first. Then at most three short lines: what was skipped, when to add it. No essays or design notes. Pattern: `[code] → skipped: [X], add when [Y].`";
const SHARED_NOT_LAZY: &str = "Never simplify away: input validation at trust boundaries, error handling that prevents data loss, security, accessibility, anything explicitly requested. Non-trivial logic leaves ONE runnable check behind (an assert-based self-check or one small test file; no frameworks). Trivial one-liners need no test.";
const SHARED_PERSISTENCE: &str = "ACTIVE EVERY RESPONSE. No drift back to over-building. Still active if unsure.";

/// Gabungan prompt per level (`.join(" ")` asal), dihitung sekali.
fn buildPrompts() -> std::collections::HashMap<&'static str, String> {
    use std::collections::HashMap;
    let mut m: HashMap<&'static str, String> = HashMap::new();
    m.insert(PONYTAIL_LEVELS::LITE, [SHARED_PERSONA, "Lite: build what's asked, but name the lazier alternative in one line. User picks.", SHARED_LADDER, SHARED_RULES, SHARED_OUTPUT, SHARED_NOT_LAZY, SHARED_PERSISTENCE].join(" "));
    m.insert(PONYTAIL_LEVELS::FULL, [SHARED_PERSONA, "Full: the ladder enforced. Stdlib and native first. Shortest diff, shortest explanation.", SHARED_LADDER, SHARED_RULES, SHARED_OUTPUT, SHARED_NOT_LAZY, SHARED_PERSISTENCE].join(" "));
    m.insert(PONYTAIL_LEVELS::ULTRA, [SHARED_PERSONA, "Ultra: YAGNI extremist. Deletion before addition. Ship the one-liner and challenge the rest of the requirement in the same response.", SHARED_LADDER, SHARED_RULES, SHARED_OUTPUT, SHARED_NOT_LAZY, SHARED_PERSISTENCE].join(" "));
    m
}

/// `PONYTAIL_PROMPTS` asal: level -> prompt utuh.
pub fn prompts() -> std::collections::HashMap<&'static str, String> {
    buildPrompts()
}

pub fn ponytail_prompts() -> std::collections::HashMap<&'static str, String> {
    buildPrompts()
}

/// Padanan `CAVEMAN_PROMPTS[level]`/`PONYTAIL_PROMPTS[level]` asal: None bila level tak dikenal.
pub fn promptFor(level: &str) -> Option<String> {
    buildPrompts().remove(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_resolve() {
        assert!(promptFor(PONYTAIL_LEVELS::LITE).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(PONYTAIL_LEVELS::FULL).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(PONYTAIL_LEVELS::ULTRA).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor("unknown-level").is_none());
    }
}
