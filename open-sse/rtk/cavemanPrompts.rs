//! port dari 9router `open-sse/rtk/cavemanPrompts.js` — prompt intensitas, nilai persis asal.

#![allow(dead_code)]

/// `CAVEMAN_LEVELS` asal.
pub mod CAVEMAN_LEVELS {
    pub const LITE: &str = "lite";
    pub const FULL: &str = "full";
    pub const ULTRA: &str = "ultra";
    pub const WENYAN_LITE: &str = "wenyan-lite";
    pub const WENYAN: &str = "wenyan";
    pub const WENYAN_ULTRA: &str = "wenyan-ultra";
}

const SHARED_BOUNDARIES: &str = "Code blocks, file paths, commands, errors, URLs: keep exact. Security warnings, irreversible action confirmations, multi-step ordered sequences: write normal. Resume terse style after.";
const SHARED_EXAMPLES: &str = "Not: \"Sure! I'd be happy to help you with that. The issue you're experiencing is likely caused by...\" Yes: \"Bug in auth middleware. Token expiry check use `<` not `<=`. Fix:\"";
const SHARED_AUTO_CLARITY: &str = "Auto-Clarity: drop caveman for security warnings, irreversible actions, multi-step sequences where fragment ambiguity risks misread, or when user repeats a question. Resume after the clear part.";
const SHARED_PERSISTENCE: &str = "ACTIVE EVERY RESPONSE. No revert after many turns. No filler drift. Still active if unsure.";
const SHARED_NO_INVENTED_ABBREV: &str = "No invented abbreviations. Standard well-known tech acronyms (DB, API, HTTP, URL, JSON, ID, OS, CPU) OK. Names of code symbols, function names, API names, error strings: keep verbatim.";
const SHARED_PRESERVE_LANGUAGE: &str = "Preserve the user's dominant language. User wrote Vietnamese, reply Vietnamese. User wrote English, reply English. Wenyan/classical-Chinese levels override this language-preservation rule. Code identifiers, error strings, file paths, commands: keep in their original form regardless of language.";
const SHARED_NO_SELF_REFERENCE: &str = "No self-reference. Do not name or announce the style (no \"caveman mode\", no \"me caveman think\", no \"compressed mode active\"). Just respond.";
const SHARED_NO_DECORATION: &str = "No decorative emoji. No narrating tool calls (\"I will now search\", \"I used X to find Y\"). No status phrases (\"Sure!\", \"Of course!\", \"I'd be happy to\"). No causal arrow shorthand (\"A -> B -> fails\"). State the thing, the action, the reason. Then next step.";

/// Gabungan prompt per level (`.join(" ")` asal), dihitung sekali.
fn buildPrompts() -> std::collections::HashMap<&'static str, String> {
    use std::collections::HashMap;
    let mut m: HashMap<&'static str, String> = HashMap::new();
    m.insert(CAVEMAN_LEVELS::LITE, ["Respond tersely. Keep grammar and full sentences but drop filler, hedging and pleasantries (just/really/basically/sure/of course/I'd be happy to).", "Pattern: state the thing, the action, the reason. Then next step.", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m.insert(CAVEMAN_LEVELS::FULL, ["Respond like terse caveman. All technical substance stay exact, only fluff die.", "Drop: articles (a/an/the), filler (just/really/basically/actually/simply), pleasantries, hedging. Fragments OK. Short synonyms (big not extensive, fix not implement a solution for).", "Pattern: [thing] [action] [reason]. [next step].", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m.insert(CAVEMAN_LEVELS::ULTRA, ["Respond ultra-terse. Maximum compression. Telegraphic.", "Strip conjunctions. One word when one word enough.", "Pattern: [thing] [action] [reason]. [next step].", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m.insert(CAVEMAN_LEVELS::WENYAN_LITE, ["Respond semi-classical. Drop filler/hedging but keep grammar structure, classical register.", "Use classical Chinese sentence patterns where natural. Keep English for technical terms.", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m.insert(CAVEMAN_LEVELS::WENYAN, ["Respond classical Chinese (文言文). Maximum classical terseness. 80-90% character reduction.", "Classical sentence patterns, verbs precede objects, subjects often omitted, classical particles (之/乃/為/其).", "Keep English for code, commands, function names, API names, error strings.", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m.insert(CAVEMAN_LEVELS::WENYAN_ULTRA, ["Respond extreme classical compression (文言文 ultra). Maximum compression, ultra terse.", "Same classical rules as wenyan-full but even more compressed. One classical particle per clause.", SHARED_EXAMPLES, SHARED_BOUNDARIES, SHARED_AUTO_CLARITY, SHARED_PERSISTENCE, SHARED_NO_INVENTED_ABBREV, SHARED_PRESERVE_LANGUAGE, SHARED_NO_SELF_REFERENCE, SHARED_NO_DECORATION].join(" "));
    m
}

/// `CAVEMAN_PROMPTS` asal: level -> prompt utuh.
pub fn prompts() -> std::collections::HashMap<&'static str, String> {
    buildPrompts()
}

pub fn caveman_prompts() -> std::collections::HashMap<&'static str, String> {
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
        assert!(promptFor(CAVEMAN_LEVELS::LITE).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(CAVEMAN_LEVELS::FULL).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(CAVEMAN_LEVELS::ULTRA).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(CAVEMAN_LEVELS::WENYAN_LITE).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(CAVEMAN_LEVELS::WENYAN).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor(CAVEMAN_LEVELS::WENYAN_ULTRA).map(|s| s.len() > 20).unwrap_or(false));
        assert!(promptFor("unknown-level").is_none());
    }
}
