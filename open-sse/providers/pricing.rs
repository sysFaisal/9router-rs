//! Pricing — port minimal dari 9router `open-sse/providers/pricing.js` (541 baris).
//!
//! ponytail: slice ini HANYA memport `matchPattern` (JS line 432) — satu-satunya
//! ekspor pricing.js yang dipakai capabilities.js. Katalog harga
//! (`MODEL_PRICING`/`PATTERN_PRICING`/`PROVIDER_PRICING`/`ZERO_PRICING`/
//! `getPricingForModel`) SENGAJA tidak diport di sini; port saat konsumennya
//! (halaman pricing/dashboard) landing, bukan sekarang.

/// Match a model ID against a glob pattern (`*` = wildcard). Case-insensitive,
/// anchored — cermin persis `matchPattern` JS: regex `^` + segmen antar-`*`
/// yang di-escape (karakter regex lain literal) digabung `.*` + `$`, flag `i`.
pub fn match_pattern(pattern: &str, model: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let m: Vec<char> = model.to_lowercase().chars().collect();
    wildcard_match(&p, &m)
}

/// Glob matcher ekspedisi-greedy untuk satu-satunya wildcard `*`:
/// karakter lain selalu literal (JS meng-escape semua metakarakter regex).
fn wildcard_match(p: &[char], m: &[char]) -> bool {
    let (mut pi, mut mi) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while mi < m.len() {
        if pi < p.len() && p[pi] == m[mi] {
            pi += 1;
            mi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = mi;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            mi = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::match_pattern;

    #[test]
    fn star_glob_and_case() {
        assert!(match_pattern("*claude*", "anthropic/claude-opus-4-8"));
        assert!(match_pattern("*GPT-5*", "gpt-5-codex"));
        assert!(match_pattern("*gpt-5*", "GPT-5"));
        assert!(match_pattern("gpt-5*", "gpt-5"));
        assert!(match_pattern("*", "anything"));
        assert!(match_pattern("gpt-5", "gpt-5"));
        assert!(!match_pattern("gpt-5", "gpt-5-codex"));
        assert!(!match_pattern("*gpt-5*", "gpt-4o"));
    }

    #[test]
    fn first_match_ordering_gpt5_never_falls_to_gpt4() {
        // Urutan PATTERN_CAPABILITIES menentukan pemenang; di sini dibuktikan
        // primitifnya: "*gpt-5*" cocok untuk gpt-5*, dan TIDAK untuk pola
        // "*gpt-4*" — jadi entri gpt-5 yang lebih awal tidak pernah jatuh
        // ke entri gpt-4 generik, dan sebaliknya.
        assert!(match_pattern("*gpt-5*", "gpt-5"));
        assert!(match_pattern("*gpt-5.5*", "gpt-5.5-pro"));
        assert!(!match_pattern("*gpt-4*", "gpt-5"));
        assert!(!match_pattern("*gpt-5*", "gpt-4"));
        assert!(match_pattern("*gpt-4*", "gpt-4-turbo"));
    }

    #[test]
    fn regex_metachars_are_literal() {
        // JS meng-escape `.`/`[`/`]`/dll — hanya `*` yang spesial.
        assert!(match_pattern("*gpt-5.5*", "gpt-5.5"));
        assert!(!match_pattern("*gpt-5.5*", "gpt-5x5"));
        assert!(match_pattern("*gpt-6-sol[1m]*", "gpt-6-sol[1m]"));
        assert!(!match_pattern("*gpt-6-sol[1m]*", "gpt-6-sol1m"));
        assert!(match_pattern("*glm-5.2*", "glm-5.2"));
        assert!(!match_pattern("*glm-5.2*", "glm-5-2"));
    }
}
