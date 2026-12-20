//! Port dari 9router `src/app/api/models/test/ping.js`
//! (`pingModelByKind(model, kind, baseUrl)` — helper non-route, dipanggil
//! `models/test/route.js`).
//!
//! ponytail: multipart STT dibangun manual (boundary tetap `----9routerBoundary…`
//! mengikuti pola cloudflare upload) menggantikan FormData/Blob JS; WAV senyap
//! 250ms dibuat byte-identik. `getModelMeta` asal membaca registry statis.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

const CLI_TOKEN_SALT: &str = "9r-cli-auth";

fn create_silent_wav_file() -> Vec<u8> {
    const SAMPLE_RATE: u32 = 16_000;
    const CHANNELS: u16 = 1;
    const BITS_PER_SAMPLE: u16 = 16;
    const DURATION_MS: u32 = 250;
    let sample_count = ((SAMPLE_RATE * DURATION_MS) / 1000).max(1);
    let data_size =
        sample_count * u32::from(CHANNELS) * u32::from(bits_per_sample_div8(BITS_PER_SAMPLE));
    let mut buf = vec![0u8; (44 + data_size) as usize];
    fn put(buf: &mut [u8], offset: usize, bytes: &[u8]) {
        buf[offset..offset + bytes.len()].copy_from_slice(bytes);
    }
    put(&mut buf, 0, b"RIFF");
    buf[4..8].copy_from_slice(&((36 + data_size) as u32).to_le_bytes());
    put(&mut buf, 8, b"WAVE");
    put(&mut buf, 12, b"fmt ");
    buf[16..20].copy_from_slice(&16u32.to_le_bytes());
    buf[20..22].copy_from_slice(&1u16.to_le_bytes());
    buf[22..24].copy_from_slice(&CHANNELS.to_le_bytes());
    buf[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf[28..32].copy_from_slice(
        &(SAMPLE_RATE * u32::from(CHANNELS) * u32::from(bits_per_sample_div8(BITS_PER_SAMPLE)))
            .to_le_bytes(),
    );
    buf[32..34].copy_from_slice(&2u16.to_le_bytes());
    buf[34..36].copy_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    put(&mut buf, 36, b"data");
    buf[40..44].copy_from_slice(&data_size.to_le_bytes());
    buf
}

fn bits_per_sample_div8(bits: u16) -> u16 {
    bits / 8
}

async fn get_internal_headers(db: &crate::db::driver::DbPool) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> =
        vec![("content-type".into(), "application/json".into())];
    let mut api_key: Option<String> = None;
    if let Ok(keys) = crate::db::repos::apiKeysRepo::get_api_keys(db).await {
        let active: Vec<&Value> = keys
            .iter()
            .filter(|k| k.get("isActive").and_then(Value::as_bool) != Some(false))
            .collect();
        let chosen = active
            .iter()
            .find(|k| {
                k.get("access")
                    .and_then(|a| a.get("restricted"))
                    .and_then(Value::as_bool)
                    != Some(true)
            })
            .or_else(|| active.first());
        if let Some(k) = chosen.and_then(|k| k.get("key")).and_then(Value::as_str) {
            if !k.is_empty() {
                api_key = Some(k.to_string());
            }
        }
    }
    if let Some(key) = api_key {
        headers.push(("authorization".into(), format!("Bearer {key}")));
    }
    headers.push((
        "x-9r-cli-token".into(),
        crate::stub_shared_utils_machineId::get_consistent_machine_id(Some(CLI_TOKEN_SALT)),
    ));
    headers
}

fn get_model_meta_payload_shape(provider: &str, model: &str) -> Option<String> {
    let def = crate::registry::by_id(provider)?;
    let list = def.models()?;
    for m in list {
        if m.get("id").and_then(crate::registry::Value::as_str) == Some(model) {
            return m
                .get("payloadShape")
                .and_then(crate::registry::Value::as_str)
                .map(str::to_string);
        }
    }
    None
}

fn parse_body(text: &str) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    serde_json::from_str(text).ok()
}

fn detail_of(parsed: &Option<Value>, raw_text: &str, slice: usize) -> String {
    let detail = parsed
        .as_ref()
        .map(|p| {
            p.get("error")
                .and_then(|e| e.get("message"))
                .or_else(|| p.get("msg"))
                .or_else(|| p.get("message"))
                .or_else(|| p.get("error"))
                .cloned()
                .unwrap_or(Value::Null)
        })
        .filter(|v| !v.is_null());
    let source = detail
        .map(|v| match v {
            Value::String(s) => s,
            other => other.to_string(),
        })
        .unwrap_or_else(|| raw_text.to_string());
    source.chars().take(slice).collect()
}

fn fail(latency_ms: u64, status: u16, error: String) -> Value {
    json!({ "ok": false, "latencyMs": latency_ms, "error": error, "status": status })
}

fn ok(latency_ms: u64, status: u16) -> Value {
    json!({ "ok": true, "latencyMs": latency_ms, "error": Value::Null, "status": status })
}

async fn post_json(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    body: &Value,
) -> Result<(u16, String), String> {
    let mut req = client.post(url).timeout(Duration::from_secs(15));
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req.json(body).send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    Ok((status, text))
}

/// `pingModelByKind(model, kind, baseUrl)` asal.
pub async fn ping_model_by_kind(
    db: &crate::db::driver::DbPool,
    model: &str,
    kind: &str,
    base_url: &str,
) -> Value {
    let headers = get_internal_headers(db).await;
    let start = Instant::now();
    let client = reqwest::Client::new();

    // ponytail: gateway Rust hanya mendaftarkan /v1/* (asal Next rewrite /v1/* -> /api/v1/*); base_url dinormalisasi di sini.
    let base_url = base_url.trim_end_matches('/');
    if kind == "embedding" {
        let url = format!("{base_url}/v1/embeddings");
        let (status, raw_text) = match post_json(
            &client,
            &url,
            &headers,
            &json!({ "model": model, "input": "test" }),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => return fail(start.elapsed().as_millis() as u64, 0, e),
        };
        let latency_ms = start.elapsed().as_millis() as u64;
        let parsed = parse_body(&raw_text);
        if !(200..300).contains(&status) {
            let detail = detail_of(&parsed, &raw_text, 240);
            return fail(
                latency_ms,
                status,
                format!(
                    "HTTP {status}{}",
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(": {detail}")
                    }
                ),
            );
        }
        let has_embedding = parsed
            .as_ref()
            .and_then(|p| p.get("data"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|d| d.get("embedding"))
            .and_then(Value::as_array)
            .is_some();
        if !has_embedding {
            return fail(
                latency_ms,
                status,
                "Provider returned no embedding data".to_string(),
            );
        }
        return ok(latency_ms, status);
    }

    if kind == "image" {
        let url = format!("{base_url}/v1/images/generations");
        let (status, raw_text) = match post_json(
            &client,
            &url,
            &headers,
            &json!({ "model": model, "prompt": "test" }),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => return fail(start.elapsed().as_millis() as u64, 0, e),
        };
        let latency_ms = start.elapsed().as_millis() as u64;
        let parsed = parse_body(&raw_text);
        if !(200..300).contains(&status) {
            let detail = detail_of(&parsed, &raw_text, 240);
            return fail(
                latency_ms,
                status,
                format!(
                    "HTTP {status}{}",
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(": {detail}")
                    }
                ),
            );
        }
        let has_images = parsed
            .as_ref()
            .and_then(|p| p.get("data"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
        if !has_images {
            return fail(
                latency_ms,
                status,
                "Provider returned no image data for this model".to_string(),
            );
        }
        return ok(latency_ms, status);
    }

    if kind == "stt" {
        let url = format!("{base_url}/v1/audio/transcriptions");
        let wav = create_silent_wav_file();
        let boundary = format!("----9routerBoundary{}", uuid::Uuid::new_v4().simple());
        let mut body: Vec<u8> = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
        body.extend_from_slice(&wav);
        body.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n--{boundary}--\r\n").as_bytes());

        let mut req = client.post(&url).timeout(Duration::from_secs(15)).header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        );
        for (k, v) in &headers {
            if k.eq_ignore_ascii_case("content-type") {
                continue;
            }
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req.body(body).send().await;
        let (status, raw_text) = match resp {
            Ok(r) => {
                let s = r.status().as_u16();
                (s, r.text().await.unwrap_or_default())
            }
            Err(e) => return fail(start.elapsed().as_millis() as u64, 0, e.to_string()),
        };
        let latency_ms = start.elapsed().as_millis() as u64;
        let parsed = parse_body(&raw_text);
        if !(200..300).contains(&status) {
            let detail = detail_of(&parsed, &raw_text, 240);
            return fail(
                latency_ms,
                status,
                format!(
                    "HTTP {status}{}",
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(": {detail}")
                    }
                ),
            );
        }
        let text = parsed
            .as_ref()
            .and_then(|p| p.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if text.trim().is_empty() {
            return fail(
                latency_ms,
                status,
                "Provider returned no transcription text for this model".to_string(),
            );
        }
        return ok(latency_ms, status);
    }

    if kind == "systemone" {
        let (raw_provider, raw_model_id) = match model.find('/') {
            Some(idx) if idx > 0 => (&model[..idx], &model[idx + 1..]),
            _ => ("", model),
        };
        let resolved_provider = if raw_provider.is_empty() {
            String::new()
        } else {
            crate::sse_services::auth::resolve_provider_id(raw_provider)
        };
        let shape = if resolved_provider.is_empty() {
            None
        } else {
            get_model_meta_payload_shape(&resolved_provider, raw_model_id)
                .or_else(|| get_model_meta_payload_shape(raw_provider, raw_model_id))
        };
        let is_fields_shape = shape.as_deref() == Some("fields");

        let probe = if is_fields_shape {
            json!({
                "model": model,
                "state": "Customer: I was charged twice for my order this morning.",
                "fields": { "probe": { "type": "text", "instructions": "Extract the billing issue reported by the customer." } }
            })
        } else {
            json!({
                "model": model,
                "state": "Customer: I was charged twice for my order this morning.",
                "questions": { "probe": { "type": "noul", "instructions": "Is the customer reporting a billing problem?" } }
            })
        };
        let url = format!("{base_url}/v1/systemone");
        let (status, raw_text) = match post_json(&client, &url, &headers, &probe).await {
            Ok(v) => v,
            Err(e) => return fail(start.elapsed().as_millis() as u64, 0, e),
        };
        let latency_ms = start.elapsed().as_millis() as u64;
        let parsed = parse_body(&raw_text);
        if !(200..300).contains(&status) {
            let detail = detail_of(&parsed, &raw_text, 240);
            return fail(
                latency_ms,
                status,
                format!(
                    "HTTP {status}{}",
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(": {detail}")
                    }
                ),
            );
        }
        let answer_map = parsed.as_ref().and_then(|p| {
            if is_fields_shape {
                p.get("fields")
                    .or_else(|| p.get("values"))
                    .or_else(|| p.get("answers"))
                    .or_else(|| p.get("result"))
            } else {
                p.get("answers")
            }
        });
        let has_answers = answer_map.is_some_and(|m| m.as_object().is_some_and(|o| !o.is_empty()));
        if !has_answers {
            return fail(
                latency_ms,
                status,
                if is_fields_shape {
                    "Provider returned no extracted fields for this model".to_string()
                } else {
                    "Provider returned no answers for this model".to_string()
                },
            );
        }
        return ok(latency_ms, status);
    }

    // Default: chat completions probe (1024 tokens — reasoning models, #3010).
    let url = format!("{base_url}/v1/chat/completions");
    let probe = json!({
        "model": model,
        "max_tokens": 1024,
        "stream": false,
        "messages": [{ "role": "user", "content": "hi" }],
    });
    let (status, raw_text) = match post_json(&client, &url, &headers, &probe).await {
        Ok(v) => v,
        Err(e) => return fail(start.elapsed().as_millis() as u64, 0, e),
    };
    let latency_ms = start.elapsed().as_millis() as u64;
    let parsed0 = parse_body(&raw_text);
    let provider_id =
        crate::sse_services::auth::resolve_provider_id(model.split('/').next().unwrap_or(""));
    let parsed = parsed0.as_ref().map(|p| {
        crate::open_sse_shared_cline_envelope::unwrap_cline_envelope(p, Some(&provider_id)).clone()
    });

    if !(200..300).contains(&status) {
        let detail = detail_of(
            &parsed.clone().unwrap_or(Value::Null).into(),
            &raw_text,
            500,
        );
        // detail_of expects Option; recompute directly:
        let _ = detail;
        let detail2 = parsed
            .as_ref()
            .and_then(|p| p.get("error").and_then(|e| e.get("message")))
            .or_else(|| parsed.as_ref().and_then(|p| p.get("msg")))
            .or_else(|| parsed.as_ref().and_then(|p| p.get("message")))
            .or_else(|| parsed.as_ref().and_then(|p| p.get("error")))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| raw_text.clone());
        let detail2: String = detail2.chars().take(500).collect();
        return fail(
            latency_ms,
            status,
            format!(
                "HTTP {status}{}",
                if detail2.is_empty() {
                    String::new()
                } else {
                    format!(": {detail2}")
                }
            ),
        );
    }

    let Some(parsed) = parsed else {
        return fail(
            latency_ms,
            status,
            "Provider returned no completion choices for this model".to_string(),
        );
    };

    if let Some(provider_status) = parsed.get("status").filter(|v| !v.is_null()) {
        let status_str = match provider_status {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if status_str != "200" && status_str != "0" {
            if let Some(msg) = parsed.get("msg").or_else(|| parsed.get("message")) {
                let msg_str: String = match msg {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                }
                .chars()
                .take(240)
                .collect();
                return fail(
                    latency_ms,
                    status,
                    format!("Provider status {status_str}: {msg_str}"),
                );
            }
        }
    }

    if let Some(err) = parsed.get("error").filter(|v| !v.is_null()) {
        let text = err
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| match err {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
        let text: String = text.chars().take(240).collect();
        return fail(latency_ms, status, text);
    }

    let has_choices = parsed
        .get("choices")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let first_choice = parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let message = first_choice.get("message").cloned().unwrap_or(Value::Null);
    let has_reasoning = [
        "reasoning",
        "reasoning_content",
        "thinking",
        "thinking_content",
    ]
    .iter()
    .any(|k| {
        message
            .get(*k)
            .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.is_empty()))
    });
    let content_empty = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty();
    if has_choices
        && first_choice.get("finish_reason").and_then(Value::as_str) == Some("length")
        && content_empty
        && has_reasoning
    {
        return json!({
            "ok": true, "latencyMs": latency_ms, "error": Value::Null, "status": status,
            "note": "reasoning-only response (length-limited)"
        });
    }
    if !has_choices {
        return fail(
            latency_ms,
            status,
            "Provider returned no completion choices for this model".to_string(),
        );
    }
    ok(latency_ms, status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_wav_is_44_byte_header_plus_data() {
        let wav = create_silent_wav_file();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[36..40], b"data");
        // 16000 * 250ms = 4000 samples * 2 bytes = 8000
        assert_eq!(wav.len(), 44 + 8000);
    }
}
