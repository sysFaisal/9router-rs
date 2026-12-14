//! ponytail: port dari 9router `open-sse/services/compact.js`

use serde_json::Value;

/**
 * Get combo models from combos data
 * @param modelStr - Model string to check
 * @param combosData - Array of combos or object with combos
 * @returns Array of models or null if not a combo
 */
pub fn get_combo_models_from_data(model_str: &str, combos_data: &Value) -> Option<Vec<String>> {
    // Don't check if it's in provider/model format
    if model_str.contains('/') {
        return None;
    }

    // Handle both array and object formats
    let combos: &[Value] = match combos_data.as_array() {
        Some(arr) => arr,
        None => combos_data
            .get("combos")
            .and_then(|v| v.as_array())
            .map(|v| v.as_slice())
            .unwrap_or(&[]),
    };

    let combo = combos.iter().find(|c| {
        c.get("name").and_then(|v| v.as_str()) == Some(model_str)
    })?;
    let models = combo.get("models").and_then(|v| v.as_array())?;
    if models.is_empty() {
        return None;
    }
    Some(
        models
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
    )
}

/// Hasil satu percobaan model di `handleComboChat` asal:
/// `result.ok` → (status, status_text, body); throw → error message.
#[derive(Debug, Clone)]
pub struct ComboModelResult {
    pub ok: bool,
    pub status: u16,
    pub status_text: String,
    /// Body respons (JSON untuk jalur non-streaming); teks mentah untuk SSE.
    pub body: Option<String>,
    pub content_type: String,
}

impl ComboModelResult {
    pub fn json(status: u16, status_text: &str, body: &Value) -> Self {
        Self {
            ok: (200..300).contains(&status),
            status,
            status_text: status_text.to_string(),
            body: Some(serde_json::to_string(body).unwrap_or_default()),
            content_type: "application/json".to_string(),
        }
    }
}

/// Handle combo chat with fallback
/// @param handle_single_model - (body, modelStr) => hasil percobaan model.
/// Di Rust berupa closure sinkron/async-equivalent pemanggil (lihat
/// `handle_combo_chat_with`): sukses/client-error (<500) langsung
/// dikembalikan; 5xx/throw dicoba ke model berikutnya; semua gagal → 503
/// persis asal. SSE peek (empty-stream failover) hidup di combo.rs penuh,
/// bukan di compact.js — file ini hanya loop fallback + envelope akhir.
pub fn handle_combo_chat(
    body: &Value,
    models: &[String],
    mut handle_single_model: impl FnMut(&Value, &str) -> Result<ComboModelResult, String>,
    log: &mut crate::open_sse_services_lazy_runtime::ComboLog,
) -> ComboModelResult {
    handle_combo_chat_inner(body, models, &mut handle_single_model, log, false)
}

/// Loop fallback inti persis `compact.js`: log per model, throw → lanjut,
/// `ok || status < 500` → return, 5xx → lanjut, akhir 503 envelope
/// `{ "error": "<lastError>" }` (string, bukan object — beda dengan combo.js).
pub fn handle_combo_chat_inner<F>(
    body: &Value,
    models: &[String],
    handle_single_model: &mut F,
    log: &mut crate::open_sse_services_lazy_runtime::ComboLog,
    _peek_enabled: bool,
) -> ComboModelResult
where
    F: FnMut(&Value, &str) -> Result<ComboModelResult, String>,
{
    let mut last_error: Option<String> = None;

    for (i, model_str) in models.iter().enumerate() {
        log.info("COMBO", &format!("Trying model {}/{}: {}", i + 1, models.len(), model_str));

        let result = match handle_single_model(body, model_str) {
            Ok(r) => r,
            Err(e) => {
                last_error = Some(format!("{model_str}: {e}"));
                log.warn("COMBO", "Model threw exception, trying next");
                continue;
            }
        };

        // Success or client error - return response
        if result.ok || result.status < 500 {
            return result;
        }

        // 5xx error - try next model
        last_error = Some(format!(
            "{model_str}: {}",
            if result.status_text.is_empty() {
                result.status.to_string()
            } else {
                result.status_text.clone()
            }
        ));
        log.warn("COMBO", "Model failed, trying next");
    }

    log.warn("COMBO", "All models failed");

    // Return 503 with last error
    let msg = last_error.unwrap_or_else(|| "All combo models unavailable".to_string());
    let body = serde_json::Value::String(msg);
    ComboModelResult {
        ok: false,
        status: 503,
        status_text: String::new(),
        body: Some(
            serde_json::to_string(&serde_json::json!({ "error": body }))
                .unwrap_or_default(),
        ),
        content_type: "application/json".to_string(),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/compact.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_models_from_data() {
        let data = serde_json::json!({
            "combos": [
                {"name": "mycombo", "models": ["openai/gpt-4o", "anthropic/claude"]},
                {"name": "empty", "models": []}
            ]
        });
        assert_eq!(
            get_combo_models_from_data("mycombo", &data),
            Some(vec!["openai/gpt-4o".to_string(), "anthropic/claude".to_string()])
        );
        assert_eq!(get_combo_models_from_data("empty", &data), None);
        assert_eq!(get_combo_models_from_data("openai/gpt-4o", &data), None);
        assert_eq!(get_combo_models_from_data("nope", &data), None);
        let arr = serde_json::json!([{"name": "c1", "models": ["m1"]}]);
        assert_eq!(get_combo_models_from_data("c1", &arr), Some(vec!["m1".to_string()]));
    }

    #[test]
    fn combo_fallback_order() {
        struct NoLog;
        // log kosong: pakai ComboLog no-op lewat lazy_runtime
        let mut log = crate::open_sse_services_lazy_runtime::ComboLog::noop();
        let models = vec!["a".to_string(), "b".to_string()];
        let mut calls = 0usize;
        let r = handle_combo_chat_inner(
            &serde_json::json!({}),
            &models,
            &mut |_body: &Value, _m: &str| {
                calls += 1;
                if calls == 1 {
                    Err("boom".to_string())
                } else {
                    Ok(ComboModelResult {
                        ok: true,
                        status: 200,
                        status_text: "OK".to_string(),
                        body: Some("done".to_string()),
                        content_type: "text/plain".to_string(),
                    })
                }
            },
            &mut log,
            false,
        );
        assert_eq!(r.status, 200);
        assert_eq!(calls, 2);
        let _ = NoLog;
    }

    #[test]
    fn combo_all_fail_503() {
        let mut log = crate::open_sse_services_lazy_runtime::ComboLog::noop();
        let models = vec!["a".to_string()];
        let r = handle_combo_chat_inner(
            &serde_json::json!({}),
            &models,
            &mut |_b: &Value, _m: &str| {
                Ok(ComboModelResult {
                    ok: false,
                    status: 502,
                    status_text: "Bad Gateway".to_string(),
                    body: None,
                    content_type: "application/json".to_string(),
                })
            },
            &mut log,
            false,
        );
        assert_eq!(r.status, 503);
        assert!(r.body.unwrap().contains("a: Bad Gateway"));
    }
}
