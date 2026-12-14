//! Helper pencarian pola declarative sangat kecil (tanpa crate `regex`),
//! dipakai validator subset di `deepseekWebToolBinding.rs`.
//!
//! Mendukung subset yang dipakai JSON Schema `pattern`/`patternProperties`
//! di repo ini: anchor `^`/`$`, literal, `.`/`.*`, `\d`/`\w`/`\s` (+
//! negasinya), kelas karakter `[...]` dengan range dan negasi `[^...]`,
//! escape literal. Pola di luar subset (grup, alternasi, kuantifier
//! `{m,n}`, backreference) menghasilkan `true` (fail-open) — lihat catatan
//! ponytail di pemanggil: binding utama adalah `const` nonce, bukan pola.

/// Pencarian tak beranchor: pola harus match di suatu posisi di `text`.
pub fn pattern_search_simple(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let anchored_start = !p.is_empty() && p[0] == '^';
    let start = if anchored_start { 1 } else { 0 };
    let end_anchor = !p.is_empty() && p[p.len() - 1] == '$' && !is_escaped(&p, p.len() - 1);
    let tokens = match tokenize(&p[start..p.len() - if end_anchor { 1 } else { 0 }]) {
        Some(tokens) => tokens,
        None => return true,
    };
    let starts: Vec<usize> = if anchored_start {
        vec![0]
    } else {
        (0..=t.len()).collect()
    };
    for s in starts {
        if match_here(&tokens, 0, &t, s) {
            if end_anchor {
                // match_here mengizinkan sisa teks; untuk anchor akhir kita
                // perlu konsumsi sampai akhir: coba semua ujung via star.
                if match_to_end(&tokens, &t, s) {
                    return true;
                }
            } else {
                return true;
            }
        }
    }
    false
}

fn is_escaped(p: &[char], idx: usize) -> bool {
    let mut count = 0;
    let mut i = idx;
    while i > 0 {
        i -= 1;
        if p[i] == '\\' {
            count += 1;
        } else {
            break;
        }
    }
    count % 2 == 1
}

#[derive(Debug, Clone)]
enum Token {
    AnyChar, // .
    Literal(char),
    Digit, // \d
    NotDigit,
    Word, // \w
    NotWord,
    Space, // \s
    NotSpace,
    Class { negated: bool, ranges: Vec<(char, char)>, singles: Vec<char> },
}

fn tokenize(p: &[char]) -> Option<Vec<(Token, bool)>> {
    // (token, greedy-star)
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let (token, next) = parse_token(p, i)?;
        i = next;
        let star = i < p.len() && p[i] == '*';
        if star {
            i += 1;
        }
        // '+' ditangani sebagai satu-wajib + star pada token berikutnya
        // bila ada; tanpa token berikutnya pola fail-open.
        if i < p.len() && p[i] == '+' {
            if star {
                return None;
            }
            tokens.push((token.clone(), false));
            i += 1;
            tokens.push((token, true));
            continue;
        }
        if i < p.len() && p[i] == '?' {
            return None; // kuantifier opsional di luar subset
        }
        if i < p.len() && p[i] == '{' {
            return None;
        }
        tokens.push((token, star));
    }
    Some(tokens)
}

fn parse_token(p: &[char], i: usize) -> Option<(Token, usize)> {
    match p[i] {
        '.' => Some((Token::AnyChar, i + 1)),
        '\\' => {
            let next = *p.get(i + 1)?;
            let token = match next {
                'd' => Token::Digit,
                'D' => Token::NotDigit,
                'w' => Token::Word,
                'W' => Token::NotWord,
                's' => Token::Space,
                'S' => Token::NotSpace,
                '.' | '*' | '+' | '?' | '^' | '$' | '[' | ']' | '(' | ')' | '|' | '\\' | '/' | '-' => {
                    Token::Literal(next)
                }
                _ => return None,
            };
            Some((token, i + 2))
        }
        '[' => {
            let (token, next) = parse_class(p, i)?;
            Some((token, next))
        }
        '(' | ')' | '|' => None,
        c => Some((Token::Literal(c), i + 1)),
    }
}

fn parse_class(p: &[char], start: usize) -> Option<(Token, usize)> {
    let mut i = start + 1;
    let negated = if i < p.len() && p[i] == '^' {
        i += 1;
        true
    } else {
        false
    };
    let mut ranges = Vec::new();
    let mut singles = Vec::new();
    let mut first = true;
    while i < p.len() {
        if p[i] == ']' && !first {
            return Some((
                Token::Class {
                    negated,
                    ranges,
                    singles,
                },
                i + 1,
            ));
        }
        first = false;
        let lo = if p[i] == '\\' {
            let c = *p.get(i + 1)?;
            i += 2;
            c
        } else {
            let c = p[i];
            i += 1;
            c
        };
        if i < p.len() && p[i] == '-' && i + 1 < p.len() && p[i + 1] != ']' {
            i += 1;
            let hi = if p[i] == '\\' {
                let c = *p.get(i + 1)?;
                i += 2;
                c
            } else {
                let c = p[i];
                i += 1;
                c
            };
            ranges.push((lo, hi));
        } else {
            singles.push(lo);
        }
    }
    None
}

fn token_matches(token: &Token, c: char) -> bool {
    match token {
        Token::AnyChar => c != '\n',
        Token::Literal(l) => c == *l,
        Token::Digit => c.is_ascii_digit(),
        Token::NotDigit => !c.is_ascii_digit(),
        Token::Word => c.is_ascii_alphanumeric() || c == '_',
        Token::NotWord => !(c.is_ascii_alphanumeric() || c == '_'),
        Token::Space => c.is_whitespace(),
        Token::NotSpace => !c.is_whitespace(),
        Token::Class {
            negated,
            ranges,
            singles,
        } => {
            let inside = singles.contains(&c)
                || ranges.iter().any(|(lo, hi)| *lo <= c && c <= *hi);
            inside ^ *negated
        }
    }
}

fn match_here(tokens: &[(Token, bool)], idx: usize, text: &[char], pos: usize) -> bool {
    if idx == tokens.len() {
        return true;
    }
    let (token, star) = &tokens[idx];
    if *star {
        // greedy: coba konsumsi sebanyak mungkin dulu
        let mut max = pos;
        while max < text.len() && token_matches(token, text[max]) {
            max += 1;
        }
        let mut end = max;
        loop {
            if match_here(tokens, idx + 1, text, end) {
                return true;
            }
            if end == pos {
                return false;
            }
            end -= 1;
        }
    } else {
        pos < text.len()
            && token_matches(token, text[pos])
            && match_here(tokens, idx + 1, text, pos + 1)
    }
}

fn match_to_end(tokens: &[(Token, bool)], text: &[char], start: usize) -> bool {
    // Konsumsi tepat sampai akhir: gunakan match_here dengan token akhir
    // yang dipaksa menyentuh ujung — pendekatan: coba setiap posisi ujung
    // yang dimungkinkan star; tanpa star, panjang tetap.
    let fixed: usize = tokens.iter().filter(|(_, star)| !*star).count();
    let variable_tokens = tokens.iter().filter(|(_, star)| *star).count();
    if variable_tokens == 0 {
        return start + fixed == text.len() && match_here(tokens, 0, text, start);
    }
    // Ada star: backtracking penuh sampai akhir.
    match_to_end_rec(tokens, 0, text, start)
}

fn match_to_end_rec(tokens: &[(Token, bool)], idx: usize, text: &[char], pos: usize) -> bool {
    if idx == tokens.len() {
        return pos == text.len();
    }
    let (token, star) = &tokens[idx];
    if *star {
        let mut end = pos;
        loop {
            if match_to_end_rec(tokens, idx + 1, text, end) {
                return true;
            }
            if end >= text.len() || !token_matches(token, text[end]) {
                return false;
            }
            end += 1;
        }
    } else {
        pos < text.len()
            && token_matches(token, text[pos])
            && match_to_end_rec(tokens, idx + 1, text, pos + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_patterns() {
        assert!(pattern_search_simple("^abc$", "abc"));
        assert!(!pattern_search_simple("^abc$", "abcd"));
        assert!(pattern_search_simple("b+c", "xxbbcxx"));
        assert!(pattern_search_simple(r"^\d+$", "12345"));
        assert!(!pattern_search_simple(r"^\d+$", "12a45"));
        assert!(pattern_search_simple("[a-z]+", "9abc9"));
        assert!(!pattern_search_simple("^[^0-9]+$", "abc1"));
        assert!(pattern_search_simple("a.*z", "a123z"));
        assert!(!pattern_search_simple("^a.*z$", "a123"));
        assert!(pattern_search_simple(r"\w+", "!!hi!!"));
        // Di luar subset: fail-open.
        assert!(pattern_search_simple("(ab|cd)", "zz"));
    }
}
