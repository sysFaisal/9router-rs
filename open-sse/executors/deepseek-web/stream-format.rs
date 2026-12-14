//! Port dari 9router `open-sse/executors/deepseek-web/stream-format.js` (35 baris).
//!
//! Pure formatting konten/citation DeepSeek stream. Nama mengikuti mapping
//! JS: `isThinkingModel -> is_thinking_model`, `isSearchModel ->
//! is_search_model`, `cleanDeepSeekToken -> clean_deepseek_token`,
//! `formatStreamContent -> format_stream_content`,
//! `appendSearchCitations -> append_search_citations`.
//!
//! Regex asal direplikasi manual (tidak ada crate regex; dependency baru
//! dilarang):
//! - `/FINISHED/g` — hapus semua kemunculan literal `FINISHED`.
//! - `/^(SEARCH|WEB_SEARCH|SEARCHING)\s*/i` — awal string case-insensitive
//!   + whitespace JS (`\s` = [ \t\n\v\f\r\u00a0\u1680\u2000-\u200a\u2028
//!   \u2029\u202f\u205f\u3000\ufeff]; dipersempit ke yang lazim muncul di
//!   token DeepSeek — awalan token selalu ASCII whitespace).
//! - `/\[citation:(\d+)\]/g` — `[citation:` + digit ASCII+ + `]`.
//!
//! `searchResults` asal adalah array object `{cite_index, title, url}`;
//! di sini `&[JsonValue]` (object JSON) — `filter(r => r.cite_index)`
//! memakai truthiness JS pada nilai `cite_index`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `isThinkingModel(model)` asal.
pub fn is_thinking_model(model: &str) -> bool {
    let m = model.to_lowercase();
    m.contains("think") || m.contains("r1") || m.contains("reason")
}

/// `isSearchModel(model)` asal.
pub fn is_search_model(model: &str) -> bool {
    let m = model.to_lowercase();
    m.contains("search") || m.contains("fold")
}

/// Whitespace JS `\s` yang relevan di awal token (ASCII + NBSP).
fn is_js_space_at(bytes: &[u8], mut i: usize) -> Option<usize> {
    if i >= bytes.len() {
        return None;
    }
    match bytes[i] {
        b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' => Some(i + 1),
        0xc2 if bytes.get(i + 1) == Some(&0xa0) => {
            i += 2;
            Some(i)
        }
        _ => None,
    }
}

/// `cleanDeepSeekToken(text)` asal:
/// `text.replace(/FINISHED/g, "").replace(/^(SEARCH|WEB_SEARCH|SEARCHING)\s*/i, "")`.
pub fn clean_deepseek_token(text: &str) -> String {
    // Langkah 1: /FINISHED/g — String.replace global pada literal.
    let step1 = text.replace("FINISHED", "");
    // Langkah 2: /^(SEARCH|WEB_SEARCH|SEARCHING)\s*/i — alternation JS
    // leftmost-first: alternatif pertama yang cocok literal menang karena
    // `\s*` boleh kosong. Untuk "SEARCHING", SEARCH menang, menyisakan
    // "ING..." (terverifikasi di node). Urutan di bawah persis asal.
    let lower = step1.to_ascii_lowercase();
    let mut rest_start: Option<usize> = None;
    for alt in ["search", "web_search", "searching"] {
        if lower.starts_with(alt) {
            rest_start = Some(alt.len());
            break;
        }
    }
    let Some(start) = rest_start else {
        return step1;
    };
    // \s* greedy: semua whitespace JS berurutan.
    let bytes = step1.as_bytes();
    let mut i = start;
    loop {
        match is_js_space_at(bytes, i) {
            Some(next) => i = next,
            None => break,
        }
    }
    step1[i..].to_string()
}

/// Ganti semua `/\[citation:(\d+)\]/g` dengan format JS hasil replace:
/// - silent: `""` (replace dengan string kosong)
/// - normal: `"[$1]"` — `$1` = grup digit.
fn replace_citation(text: &str, silent: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' && text[i..].starts_with("[citation:") {
            let digits_start = i + "[citation:".len();
            let mut j = digits_start;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > digits_start && j < bytes.len() && bytes[j] == b']' {
                if !silent {
                    out.push('[');
                    out.push_str(&text[digits_start..j]);
                    out.push(']');
                }
                i = j + 1;
                continue;
            }
        }
        // salin satu char UTF-8 utuh
        let b = bytes[i];
        let len = if b < 0x80 {
            1
        } else if b >= 0xf0 {
            4
        } else if b >= 0xe0 {
            3
        } else {
            2
        };
        let end = (i + len).min(bytes.len());
        out.push_str(&text[i..end]);
        i = end;
    }
    out
}

/// `formatStreamContent(raw, model)` asal.
pub fn format_stream_content(raw: &str, model: &str) -> String {
    let text = clean_deepseek_token(raw);
    if !is_search_model(model) {
        return text;
    }
    if model.to_lowercase().contains("search-silent") {
        return replace_citation(&text, true);
    }
    replace_citation(&text, false)
}

/// Truthiness JS untuk nilai JSON (`cite_index` filter asal:
/// `r.cite_index` — 0/""/null/undefined falsy).
fn js_truthy_cite(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `appendSearchCitations(searchResults, model)` asal:
/// filter `cite_index` truthy, sort naik `(a.cite_index || 0) -
/// (b.cite_index || 0)`, map `[${cite_index}]: [${title}](${url})`
/// gabung "\n".
pub fn append_search_citations(search_results: &[JsonValue], model: &str) -> String {
    if search_results.is_empty() || model.to_lowercase().contains("search-silent") {
        return String::new();
    }
    let mut items: Vec<&JsonValue> = search_results
        .iter()
        .filter(|r| js_truthy_cite(r.get("cite_index")))
        .collect();
    // JS sort stabil dengan komparator numerik; cite_index dikonversi via
    // `|| 0` (falsy → 0). Nilai non-number truthy (mis. string) menghasilkan
    // NaN di JS → diperlakukan 0 oleh sort (spec: NaN → +0). Di sini
    // non-number → 0.
    let key = |r: &JsonValue| -> f64 {
        match r.get("cite_index") {
            Some(JsonValue::Number(n)) => n.as_f64().unwrap_or(0.0),
            _ => 0.0,
        }
    };
    items.sort_by(|a, b| {
        let ka = key(a);
        let kb = key(b);
        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
    });
    items
        .iter()
        .map(|r| {
            let cite = r.get("cite_index").cloned().unwrap_or(JsonValue::Null);
            let cite_s = match &cite {
                JsonValue::String(s) => s.clone(),
                JsonValue::Number(n) => n.to_string(),
                JsonValue::Bool(b) => b.to_string(),
                _ => "undefined".to_string(),
            };
            let title = r
                .get("title")
                .and_then(JsonValue::as_str)
                .unwrap_or("undefined");
            let url = r.get("url").and_then(JsonValue::as_str).unwrap_or("undefined");
            format!("[{cite_s}]: [{title}]({url})")
        })
        .collect::<Vec<String>>()
        .join("\n")
}

pub fn module_name() -> &'static str {
    "open-sse/executors/deepseek-web/stream-format.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clean_token() {
        assert_eq!(clean_deepseek_token("FINISHEDhello FINISHED"), "hello ");
        assert_eq!(clean_deepseek_token("SEARCHING the web"), "ING the web");
        assert_eq!(clean_deepseek_token("WEB_SEARCH results"), "results");
        assert_eq!(clean_deepseek_token("search  answer"), "answer");
        assert_eq!(clean_deepseek_token("plain"), "plain");
    }

    #[test]
    fn thinking_search_flags() {
        assert!(is_thinking_model("deepseek-reasoner"));
        assert!(is_thinking_model("x-r1y"));
        assert!(!is_thinking_model("deepseek-chat"));
        assert!(is_search_model("deepseek-search"));
        assert!(is_search_model("fold-x"));
        assert!(!is_search_model("deepseek-chat"));
    }

    #[test]
    fn format_and_citations() {
        assert_eq!(
            format_stream_content("see [citation:12] here", "deepseek-search"),
            "see [12] here"
        );
        assert_eq!(
            format_stream_content("see [citation:12] here", "search-silent"),
            "see  here"
        );
        assert_eq!(
            format_stream_content("see [citation:12] here", "deepseek-chat"),
            "see [citation:12] here"
        );
        let results = vec![
            json!({"cite_index": 2, "title": "B", "url": "https://b"}),
            json!({"cite_index": 1, "title": "A", "url": "https://a"}),
            json!({"cite_index": 0, "title": "Z", "url": "https://z"}),
        ];
        assert_eq!(
            append_search_citations(&results, "deepseek-search"),
            "[1]: [A](https://a)\n[2]: [B](https://b)"
        );
        assert_eq!(append_search_citations(&results, "search-silent"), "");
        assert_eq!(append_search_citations(&[], "deepseek-search"), "");
    }
}
