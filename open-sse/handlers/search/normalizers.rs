//! Port 1:1 dari 9router `open-sse/handlers/search/normalizers.js` (336 baris).
//!
//! JS name mapping: `normalizeSearchResponse` -> [`normalize_search_response`],
//! `makeResult` -> `make_result`, `normalize*` -> `normalize_*`.
//!
//! Perbedaan yang dipaksa port:
//! - Objek JS diterjemahkan ke `serde_json::Value`; key `display_url`
//!   yang di asal bernilai `undefined` (dihilangkan `JSON.stringify`)
//!   di sini tidak dimasukkan ke object sama sekali.
//! - `new Date().toISOString()` -> `chrono::Utc::now()` format
//!   `%Y-%m-%dT%H:%M:%S%.3fZ` (bentuk sama: `...T...sssZ`).
//! - `.length` JS (unit UTF-16) -> `encode_utf16().count()` supaya
//!   panjang `content.length` sama untuk karakter astral.
//! - `structuredClone`-free: item hasil mapping dibangun baru persis
//!   field asal `makeResult`.

#![allow(dead_code)]

use serde_json::{json, Map, Value};

/// Hasil `normalizeSearchResponse` asal: `{ results, totalResults, pagination? }`.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedSearchResponse {
    pub results: Vec<Value>,
    pub total_results: Option<i64>,
    pub pagination: Option<Value>,
}

fn js_str<'a>(v: Option<&'a Value>) -> Option<&'a str> {
    v.and_then(Value::as_str)
}

/// `a || b` JS untuk string: kosong/undefined jatuh ke `b`.
fn js_or_str<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a str> {
    match js_str(a) {
        Some(s) if !s.is_empty() => Some(s),
        _ => js_str(b),
    }
}

/// `String.prototype.slice(0, max)` JS (unit UTF-16).
fn js_slice(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in s.chars() {
        let w = ch.len_utf16();
        if units + w > max {
            break;
        }
        units += w;
        out.push(ch);
    }
    out
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// `makeResult(providerId, item, idx, now)` asal.
fn make_result(provider_id: &str, item: &Value, idx: usize, now: &str) -> Value {
    let url = js_str(item.get("url")).unwrap_or("");
    let mut out = Map::new();
    out.insert("title".to_string(), Value::String(js_str(item.get("title")).unwrap_or("").to_string()));
    out.insert("url".to_string(), Value::String(url.to_string()));
    if !url.is_empty() {
        // url.replace(/^https?:\/\/(www\.)?/, "").split("?")[0]
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(url);
        let rest = rest.strip_prefix("www.").unwrap_or(rest);
        let display = rest.split('?').next().unwrap_or(rest);
        out.insert("display_url".to_string(), Value::String(display.to_string()));
    }
    out.insert("snippet".to_string(), Value::String(js_str(item.get("snippet")).unwrap_or("").to_string()));
    out.insert("position".to_string(), json!(idx + 1));
    let score = match item.get("score").and_then(Value::as_f64) {
        Some(s) => Value::from(s.clamp(0.0, 1.0)),
        None => Value::Null,
    };
    out.insert("score".to_string(), score);
    out.insert(
        "published_at".to_string(),
        js_str(item.get("published_at")).map(Value::from).unwrap_or(Value::Null),
    );
    out.insert(
        "favicon_url".to_string(),
        js_str(item.get("favicon_url")).map(Value::from).unwrap_or(Value::Null),
    );
    let content = match js_str(item.get("full_text")) {
        Some(full) if !full.is_empty() => json!({
            "format": js_str(item.get("text_format")).unwrap_or("text"),
            "text": full,
            "length": full.encode_utf16().count(),
        }),
        _ => Value::Null,
    };
    out.insert("content".to_string(), content);
    out.insert(
        "metadata".to_string(),
        json!({
            "author": js_str(item.get("author")).map(Value::from).unwrap_or(Value::Null),
            "language": Value::Null,
            "source_type": js_str(item.get("source_type")).map(Value::from).unwrap_or(Value::Null),
            "image_url": js_str(item.get("image_url")).map(Value::from).unwrap_or(Value::Null),
        }),
    );
    out.insert(
        "citation".to_string(),
        json!({ "provider": provider_id, "retrieved_at": now, "rank": idx + 1 }),
    );
    out.insert("provider_raw".to_string(), Value::Null);
    Value::Object(out)
}

fn empty(total_results: Option<i64>) -> NormalizedSearchResponse {
    NormalizedSearchResponse {
        results: Vec::new(),
        total_results,
        pagination: None,
    }
}

fn done(results: Vec<Value>, total_results: Option<i64>) -> NormalizedSearchResponse {
    NormalizedSearchResponse {
        results,
        total_results,
        pagination: None,
    }
}

fn normalize_serper(data: &Value, _query: &str, search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = if search_type == "news" {
        data.get("news")
    } else {
        data.get("organic")
    };
    let Some(items) = items.and_then(Value::as_array) else {
        return empty(None);
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "serper",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("link")),
                    "snippet": js_or_str(item.get("snippet"), item.get("description")),
                    "published_at": js_str(item.get("date")),
                }),
                idx,
                &now,
            )
        })
        .collect();
    let total = data
        .get("searchParameters")
        .and_then(|p| p.get("totalResults"))
        .and_then(Value::as_i64);
    done(results, total)
}

fn normalize_brave(data: &Value, _query: &str, search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let container = if search_type == "news" {
        // `data.news || data`
        match data.get("news") {
            Some(v) if !v.is_null() => Some(data.get("news")),
            _ => Some(Some(data)),
        }
        .flatten()
    } else {
        data.get("web")
    };
    let items = container.and_then(|c| c.get("results")).and_then(Value::as_array);
    let Some(items) = items else {
        return empty(None);
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "brave-search",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("url")),
                    "snippet": js_str(item.get("description")),
                    "published_at": js_or_str(item.get("page_age"), item.get("age")),
                    "favicon_url": js_or_str(
                        item.get("meta_url").and_then(|m| m.get("favicon")),
                        item.get("favicon"),
                    ),
                }),
                idx,
                &now,
            )
        })
        .collect();
    let total = container
        .and_then(|c| c.get("totalCount"))
        .and_then(Value::as_i64);
    done(results, total)
}

fn normalize_perplexity(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let Some(items) = data.get("results").and_then(Value::as_array) else {
        return empty(None);
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "perplexity",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("url")),
                    "snippet": js_str(item.get("snippet")),
                    "published_at": js_or_str(item.get("date"), item.get("last_updated")),
                }),
                idx,
                &now,
            )
        })
        .collect();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_exa(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let Some(items) = data.get("results").and_then(Value::as_array) else {
        return empty(None);
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let snippet = match item.get("highlights").and_then(Value::as_array) {
                Some(hl) => js_str(hl.first()).filter(|s| !s.is_empty()).map(str::to_string),
                None => None,
            }
            .or_else(|| js_str(item.get("text")).map(|t| js_slice(t, 300)))
            .unwrap_or_default();
            make_result(
                "exa",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("url")),
                    "snippet": snippet,
                    "score": item.get("score").and_then(Value::as_f64),
                    "published_at": js_str(item.get("publishedDate")),
                    "favicon_url": js_str(item.get("favicon")),
                    "author": js_str(item.get("author")),
                    "image_url": js_str(item.get("image")),
                    "full_text": js_str(item.get("text")),
                    "text_format": "text",
                }),
                idx,
                &now,
            )
        })
        .collect();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_tavily(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let Some(items) = data.get("results").and_then(Value::as_array) else {
        return empty(None);
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "tavily",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("url")),
                    "snippet": js_str(item.get("content")).unwrap_or(""),
                    "score": item.get("score").and_then(Value::as_f64),
                    "published_at": js_str(item.get("published_date")),
                    "full_text": js_str(item.get("raw_content")),
                    "text_format": "text",
                }),
                idx,
                &now,
            )
        })
        .collect();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_desearch(data: &Value) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("data").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    make_result(
                        "desearch",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("link")),
                            "snippet": js_str(item.get("snippet")),
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    done(results, None)
}

fn normalize_tinyfish(data: &Value) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("results").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let authors = item.get("authors").and_then(Value::as_array).map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    });
                    make_result(
                        "tinyfish",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("url")),
                            "snippet": js_str(item.get("snippet")),
                            "published_at": js_str(item.get("date")),
                            "source_type": js_str(item.get("publisher")),
                            "author": authors,
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    done(results, data.get("total_results").and_then(Value::as_i64))
}

fn normalize_google_pse(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("items").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let pagemap = item.get("pagemap");
                    let image = pagemap
                        .and_then(|p| p.get("cse_image"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .and_then(|v| v.get("src"))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            pagemap
                                .and_then(|p| p.get("cse_thumbnail"))
                                .and_then(Value::as_array)
                                .and_then(|a| a.first())
                                .and_then(|v| v.get("src"))
                                .and_then(Value::as_str)
                        })
                        .or_else(|| {
                            pagemap
                                .and_then(|p| p.get("metatags"))
                                .and_then(Value::as_array)
                                .and_then(|a| a.first())
                                .and_then(|v| v.get("og:image"))
                                .and_then(Value::as_str)
                        });
                    make_result(
                        "google-pse",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("link")),
                            "snippet": js_str(item.get("snippet")),
                            "image_url": image,
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let raw = data
        .get("searchInformation")
        .and_then(|s| s.get("totalResults"))
        .or_else(|| {
            data.get("queries")
                .and_then(|q| q.get("request"))
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(|r| r.get("totalResults"))
        });
    let total = match raw {
        Some(Value::String(s)) => s.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n as i64),
        Some(v) => v.as_i64(),
        None => None,
    };
    done(results, total)
}

fn normalize_linkup(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("results").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    make_result(
                        "linkup",
                        &json!({
                            "title": js_or_str(item.get("name"), item.get("title")),
                            "url": js_str(item.get("url")),
                            "snippet": js_or_str(item.get("content"), item.get("snippet")).unwrap_or(""),
                            "source_type": js_str(item.get("type")).unwrap_or("web"),
                            "image_url": js_or_str(item.get("image_url"), item.get("imageUrl")),
                            "full_text": js_str(item.get("content")),
                            "text_format": "text",
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_search_api(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data
        .get("organic_results")
        .and_then(Value::as_array)
        .or_else(|| data.get("top_stories").and_then(Value::as_array));
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    make_result(
                        "searchapi",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("link")),
                            "snippet": js_or_str(item.get("snippet"), item.get("description")).unwrap_or(""),
                            "published_at": js_or_str(item.get("date"), item.get("published_at")),
                            "favicon_url": js_str(item.get("favicon")),
                            "author": js_str(item.get("source")),
                            "image_url": js_str(item.get("thumbnail")),
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let raw = data.get("search_information").and_then(|s| s.get("total_results"));
    let total = match raw {
        Some(Value::Number(_)) => raw.and_then(Value::as_i64),
        Some(Value::String(s)) => s.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n as i64),
        _ => None,
    };
    let fallback_len = results.len() as i64;
    done(results, Some(total.unwrap_or(fallback_len)))
}

fn normalize_youcom(data: &Value, _query: &str, search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let container = match data.get("results") {
        Some(v) if v.is_object() => Some(v),
        _ => None,
    };
    let section = if search_type == "news" {
        container
            .and_then(|c| c.get("news"))
            .filter(|v| !v.is_null())
            .unwrap_or(&Value::Null)
    } else {
        container
            .and_then(|c| c.get("web"))
            .filter(|v| !v.is_null())
            .unwrap_or(&Value::Null)
    };
    let items = section.as_array();
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let first_snippet = item
                        .get("snippets")
                        .and_then(Value::as_array)
                        .and_then(|a| a.iter().find_map(Value::as_str));
                    let (livecrawl_text, livecrawl_format): (Option<&str>, &str) =
                        match js_str(item.get("markdown")) {
                            Some(t) => (Some(t), "markdown"),
                            None => (js_str(item.get("html")), "html"),
                        };
                    make_result(
                        "youcom",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("url")),
                            "snippet": first_snippet
                                .filter(|s| !s.is_empty())
                                .or_else(|| js_str(item.get("description")))
                                .unwrap_or(""),
                            "published_at": js_str(item.get("page_age")),
                            "favicon_url": js_str(item.get("favicon_url")),
                            "image_url": js_str(item.get("thumbnail_url")),
                            "source_type": search_type,
                            "full_text": livecrawl_text,
                            "text_format": livecrawl_text.map(|_| livecrawl_format),
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_searxng(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("results").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let source_type = item
                        .get("engines")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                        .or_else(|| js_str(item.get("engine")).map(str::to_string))
                        .or_else(|| js_str(item.get("category")).map(str::to_string));
                    make_result(
                        "searxng",
                        &json!({
                            "title": js_str(item.get("title")),
                            "url": js_str(item.get("url")),
                            "snippet": js_or_str(item.get("content"), item.get("snippet")).unwrap_or(""),
                            "published_at": js_or_str(item.get("publishedDate"), item.get("published_date")),
                            "source_type": source_type,
                            "image_url": js_or_str(item.get("thumbnail"), item.get("img_src")),
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn percent_encode(s: &str) -> String {
    // encodeURIComponent asal (xquik url pengarang).
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn normalize_xquik(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items = data.get("tweets").and_then(Value::as_array);
    let results: Vec<Value> = items
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let username = js_str(item.get("author").and_then(|a| a.get("username"))).unwrap_or("");
                    let author_name = js_str(item.get("author").and_then(|a| a.get("name"))).unwrap_or("");
                    let tweet_id = match item.get("id") {
                        Some(Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => String::new(),
                    };
                    let url = if !username.is_empty() && !tweet_id.is_empty() {
                        format!(
                            "https://x.com/{}/status/{}",
                            percent_encode(username),
                            percent_encode(&tweet_id)
                        )
                    } else if !tweet_id.is_empty() {
                        format!("https://x.com/i/web/status/{}", percent_encode(&tweet_id))
                    } else {
                        String::new()
                    };
                    let author = if !username.is_empty() {
                        Some(format!("@{username}"))
                    } else if !author_name.is_empty() {
                        Some(author_name.to_string())
                    } else {
                        None
                    };
                    let title = match &author {
                        Some(a) => format!("{a} on X"),
                        None => "X post".to_string(),
                    };
                    let image_url = item
                        .get("media")
                        .and_then(Value::as_array)
                        .and_then(|m| m.iter().find_map(|media| js_str(media.get("mediaUrl"))));
                    let text = js_str(item.get("text"));
                    make_result(
                        "xquik",
                        &json!({
                            "title": title,
                            "url": url,
                            "snippet": text.unwrap_or(""),
                            "published_at": js_str(item.get("createdAt")),
                            "author": author,
                            "image_url": image_url,
                            "source_type": "x_post",
                            "full_text": text,
                            "text_format": "text",
                        }),
                        idx,
                        &now,
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let next_cursor = js_str(data.get("next_cursor")).filter(|s| !s.is_empty()).map(str::to_string);
    NormalizedSearchResponse {
        results,
        total_results: None,
        pagination: Some(json!({
            "has_more": data.get("has_next_page").and_then(Value::as_bool).unwrap_or(false),
            "next_cursor": next_cursor,
        })),
    }
}

fn normalize_ollama_search(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let items_owned: Vec<Value>;
    let items: &[Value] = match data.get("results").and_then(Value::as_array) {
        Some(a) => a,
        None => match data.as_array() {
            Some(a) => a,
            None => {
                items_owned = Vec::new();
                &items_owned
            }
        },
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "ollama-search",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_str(item.get("url")),
                    "snippet": js_or_str(item.get("content"), item.get("snippet")).unwrap_or(""),
                    "full_text": js_str(item.get("content")),
                    "text_format": "text",
                    "published_at": js_str(item.get("published_at")),
                    "source_type": js_str(item.get("source")),
                }),
                idx,
                &now,
            )
        })
        .collect();
    let len = results.len() as i64;
    done(results, Some(len))
}

fn normalize_glm_search(data: &Value, _query: &str, _search_type: &str) -> NormalizedSearchResponse {
    let now = now_iso();
    let mut payload_owned: Value = Value::Null;
    let mut payload: &Value = data;
    if let Some(text) = data
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
    {
        payload_owned = serde_json::from_str(text).unwrap_or(Value::Object(Map::new()));
        payload = &payload_owned;
    }
    let items: &[Value] = match payload.get("results").and_then(Value::as_array) {
        Some(a) => a,
        None => match payload.get("news").and_then(Value::as_array) {
            Some(a) => a,
            None => match payload.as_array() {
                Some(a) => a,
                None => &[],
            },
        },
    };
    let results: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            make_result(
                "glm",
                &json!({
                    "title": js_str(item.get("title")),
                    "url": js_or_str(item.get("link"), item.get("url")),
                    "snippet": js_str(item.get("content")).unwrap_or(""),
                    "published_at": js_or_str(item.get("publish_date"), item.get("published_at")),
                    "favicon_url": js_str(item.get("icon")),
                    "source_type": js_str(item.get("media")),
                }),
                idx,
                &now,
            )
        })
        .collect();
    let len = results.len() as i64;
    done(results, Some(len))
}

/// Dispatch ke normalizer yang tepat berdasarkan `providerId` asal:
/// `normalizeSearchResponse(providerId, data, query, searchType)`.
pub fn normalize_search_response(
    provider_id: &str,
    data: &Value,
    query: &str,
    search_type: &str,
) -> NormalizedSearchResponse {
    match provider_id {
        "serper" => normalize_serper(data, query, search_type),
        "brave-search" => normalize_brave(data, query, search_type),
        "desearch" => normalize_desearch(data),
        "perplexity" => normalize_perplexity(data, query, search_type),
        "exa" => normalize_exa(data, query, search_type),
        "tavily" => normalize_tavily(data, query, search_type),
        "google-pse" => normalize_google_pse(data, query, search_type),
        "linkup" => normalize_linkup(data, query, search_type),
        "searchapi" => normalize_search_api(data, query, search_type),
        "youcom" => normalize_youcom(data, query, search_type),
        "searxng" => normalize_searxng(data, query, search_type),
        "xquik" => normalize_xquik(data, query, search_type),
        "tinyfish" => normalize_tinyfish(data),
        "ollama-search" => normalize_ollama_search(data, query, search_type),
        "glm" => normalize_glm_search(data, query, search_type),
        _ => empty(None),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/search/normalizers.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: mapping serper (news), brave (web), exa
    // (snippet fallback + score clamp + full_text), google-pse total string,
    // youcom livecrawl, xquik pagination, glm MCP envelope, unknown -> kosong.
    // Jalankan: cargo test --bin 9router-rs open_sse_handlers_search_normalizers
    #[test]
    fn normalizers_mapping_checks() {
        let serper_data = json!({
            "news": [{"title": "N1", "link": "https://www.example.com/a?x=1", "snippet": "s1", "date": "2026-01-01"}],
            "searchParameters": {"totalResults": 42}
        });
        let out = normalize_search_response("serper", &serper_data, "q", "news");
        assert_eq!(out.total_results, Some(42));
        assert_eq!(out.results.len(), 1);
        assert_eq!(out.results[0]["display_url"], "example.com/a");
        assert_eq!(out.results[0]["citation"]["provider"], "serper");
        assert_eq!(out.results[0]["position"], 1);

        let brave_data = json!({
            "web": {"results": [{"title": "B1", "url": "http://example.org/p", "description": "d"}],
                    "totalCount": 7}
        });
        let out = normalize_search_response("brave-search", &brave_data, "q", "web");
        assert_eq!(out.total_results, Some(7));
        assert_eq!(out.results[0]["display_url"], "example.org/p");

        let exa_data = json!({
            "results": [{"title": "E1", "url": "https://e.dev", "text": "body text",
                         "score": 1.7, "publishedDate": "2026-02-02", "favicon": "f.ico",
                         "author": "Ann", "image": "i.png"}]
        });
        let out = normalize_search_response("exa", &exa_data, "q", "web");
        assert_eq!(out.results[0]["score"], json!(1.0));
        assert_eq!(out.results[0]["snippet"], "body text");
        assert_eq!(out.results[0]["content"]["text"], "body text");
        assert_eq!(out.results[0]["metadata"]["author"], "Ann");

        let gpse = json!({
            "items": [{"title": "G1", "link": "https://g.dev", "snippet": "sg",
                       "pagemap": {"cse_thumbnail": [{"src": "t.png"}]}}],
            "searchInformation": {"totalResults": "123"}
        });
        let out = normalize_search_response("google-pse", &gpse, "q", "web");
        assert_eq!(out.total_results, Some(123));
        assert_eq!(out.results[0]["metadata"]["image_url"], "t.png");

        let youcom = json!({
            "results": {"web": [{"title": "Y1", "url": "https://y.dev", "markdown": "# md",
                                  "snippets": ["sn"]}], "news": []}
        });
        let out = normalize_search_response("youcom", &youcom, "q", "web");
        assert_eq!(out.results[0]["snippet"], "sn");
        assert_eq!(out.results[0]["content"]["format"], "markdown");

        let xquik = json!({
            "tweets": [{"id": "123", "text": "hi",
                        "author": {"username": "bob", "name": "Bob"},
                        "createdAt": "2026-01-01T00:00:00Z"}],
            "has_next_page": true, "next_cursor": "cur1"
        });
        let out = normalize_search_response("xquik", &xquik, "q", "x");
        assert_eq!(out.results[0]["url"], "https://x.com/bob/status/123");
        assert_eq!(out.results[0]["metadata"]["author"], "@bob");
        assert_eq!(out.pagination.as_ref().unwrap()["next_cursor"], "cur1");
        assert_eq!(out.pagination.as_ref().unwrap()["has_more"], true);

        let glm = json!({
            "result": {"content": [{"type": "text",
                "text": "{\"results\":[{\"title\":\"GL\",\"link\":\"https://gl.dev\",\"content\":\"c\",\"publish_date\":\"2026-03-03\"}]}"}]}
        });
        let out = normalize_search_response("glm", &glm, "q", "web");
        assert_eq!(out.results[0]["title"], "GL");
        assert_eq!(out.results[0]["published_at"], "2026-03-03");

        let unknown = normalize_search_response("nope", &json!({}), "q", "web");
        assert!(unknown.results.is_empty());
        assert_eq!(unknown.total_results, None);
    }
}
