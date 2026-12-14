//! Port dari 9router `open-sse/translator/request/openai-to-vertex.js`.
//! Translator: OpenAI Chat Completions -> Vertex AI (Gemini body +
//! post-process Vertex).
//! Mapping nama JS->Rust: `openaiToVertexRequest` ->
//! `openai_to_vertex_request`, `postProcessForVertex` ->
//! `post_process_for_vertex`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_vertex_request`] (akhir file asal:
//! `register(FORMATS.OPENAI, FORMATS.VERTEX, openaiToVertexRequest, null)`).
//!
//! Dependensi asal (import persis): `openai-to-gemini.js`
//! `openaiToGeminiRequest` sudah terport di file ini sebagai
//! [`super::openai_to_gemini::openai_to_gemini_request`] (tanpa parameter
//! credentials — signature publik commit b14b4d6 hanya
//! `(model, body, stream)`). JS asal meneruskan `credentials` ke
//! `openaiToGeminiRequest`, tetapi file itu sendiri tidak membaca
//! credentials pada jalur publiknya (session id hanya dibaca pada varian
//! `*_with_credentials` yang dipakai Gemini CLI/Antigravity), sehingga
//! hasil identik; parameter `credentials` di sini tetap dipertahankan
//! pada signature publik port (dibuang `_credentials`) agar sejajar
//! signature JS `openaiToVertexRequest(model, body, stream, credentials)`.
//!
//! ponytail: `DEFAULT_THINKING_VERTEX_SIGNATURE` dari
//! `/data/home/proj/9router/open-sse/config/defaultThinkingSignature.js:6`
//! — nilai persis inline sebagai konstanta lokal; file config utuh tidak
//! diport di slice ini. Upgrade path: tambahkan modul config itu lalu
//! impor dari sana.
//!
//! Perbedaan yang dipaksa bahasa: `delete part.functionCall.id` JS
//! (hapus key) menjadi `Map::remove` di Rust. Urutan key JSON mengikuti
//! urutan insert asal persis (serde_json `preserve_order` di crate root).

use serde_json::Value;

use crate::open_sse_translator::formats::FORMATS;

use super::openai_to_gemini::openai_to_gemini_request;

// ponytail: lihat header file — konstanta defaultThinkingSignature.js asal.
const DEFAULT_THINKING_VERTEX_SIGNATURE: &str = "CloBjz1rX5+yg1ILh/Ag+suum5k1f/9m/hI0XDQ33lsQIYnOHLn9KZwN0C7E4jgep5MzZvz5Se1Z1xxYrA1+Iz0Il4tabBhaDfMKNa5dGdEA3KnikfjfIpMlPaAKaQGPPWtf2hodPdBgguiZqDn+Qz2LwGEqHVJ16LVBUpeSx7UnYBLSwio8cyNy0jPijOh5QXKLTeHVdO2tKKcCCrtG2JCW3dOSrW2qA8eyAg40iQUnMNECjbcjkqB1+zrab7jX9ILwg7L9OgqYAQGPPWtfT4nzaPzSkXePAa920abYxPs3fg/RHDlg8PUVFLa+ko6qOjt7nXJTMxN0cpCwUCFX7eHHcMnA6vApyA/rXvJiAABkHZ3HilAktXRtxr/thHU0H8/4H5gT3kzoQcq9aMznrKomd3ct0mFi0ioSKnOEfoY1Mrfj00p/ZWm0tT7Wrjcm3BQXZ+T9Vrb94k+6CjtcEBrGCq8BAY89a1/vTMczqwB1NP3HCCuBdnds2vDXkj6XAYaXjsjmik8tGqwMKHz8R9RAWsx6SO6pkGEpXXpRzAaUx6c+aofsL/z1xOcN7ArCAa6uEeQKEgNngZuCP05p4+9P95epVmgOjFa4KfsPnyg+NKUkEFmpPSDrIRyMT+xERlclVcCI98/u7i8a9+vTbgzl8TRFYryClNH37K1ye5i6kqSGDUcMyiEasjke5BxbUh3i6wqMAgGPPWtfk+A+iY38QAldu117FEkTIkzbYOIt67lk9c6Ou3Y3Ct8TFHFw5QwGfSFc0YWjeTFHdm9UdV5jPK35p6VfhiRSva3w2+JLIHb4jvv5HutZPOJ3yQTt/+hUDj80oMNMbwnxNZvCEdzKS+D9vwmTACAm5H0ZetBSH2gPJXnhhuQo9AegS3wIWVR2a5k643Vx9r4u4pOvij4476lxKswIHvqsjL4jnTzRCvd44G6dn7vD0ENGb1K/i+dMRQMcOBaOxPN0ynk9bKxXWRDbZ+Rhakfr+y74z+6eYCdRPVqO9I7s+riilFuRIfaQ+U6/vuVKGIWEVKCfZZi0z6H5Xgz1xmse0u0AsittDlIKxwEBjz1rX783A0vehvUeabRia+/pX46IsN5efTAxFEBUeUce3jLuXIghkMV2b8KNhUs2G0aZldDDewRQbkluQabBMDT82N5I7reJP0VZgLIKccCL5DoGv1J7YWM2npLMIgZ6aP8aSlT3PFFJ0IXbUZUrzduczmIm6nzAJf9zxmq1aIFYw8YrgW8RjUdy0UvUmRoBEShSGUrvsyaRTl7J//KJW5utIPunFMu53GPWLidCFHzM1QA3Cj1+4zv5UXajP/V92RQayWbzCvYBAY89a1+yzoVSWukUGH7kX71Tg9dx7HA7OyKYwnYaqekG98zJfcUM/3KoiiiotW5t4xYu//ksEl36bSWvUHsRnxGByg+3WYdnZqKg0AtdRB/EXbI5PsjvS5ko96bkjSuFkY3TjHGwAM2B94K6/t6OTE/NBbxCsY9sT4d+1sbFv/iyfmfCnfvJaSzGmC9CDWKy4iqQ/vBNWps9j1JXk0p5uPAYC2BaMkxl5xoTVZqI3zAuRtQF5JLmPPy+PdqOgFxMKcLGNhwp7dbhIFLF68vCYQ9CL0NnK2d3CFk1UFVYxsi1TsolR1xahe/Rxt5HZDz/z65nevrQ";

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Post-process a Gemini-format body for Vertex AI compatibility:
/// 1. Replace all synthetic thoughtSignatures with Vertex-native signature.
/// 2. Strip `id` from functionCall and functionResponse (Vertex rejects these).
fn post_process_for_vertex(mut body: Value) -> Value {
    // `if (!body?.contents) return body;` — contents hilang/falsy no-op.
    match body.get("contents") {
        Some(c) if js_truthy(c) => {}
        _ => return body,
    }

    // Mutasi in-place pada body asli (JS mutasi referensi yang sama).
    // `if (!Array.isArray(turn.parts)) continue;` terjaga oleh
    // `get_mut("parts").and_then(as_array_mut)` di bawah.
    let Some(contents_mut) = body.get_mut("contents").and_then(|c| c.as_array_mut()) else {
        return body;
    };
    for turn in contents_mut.iter_mut() {
        let Some(parts) = turn.get_mut("parts").and_then(|p| p.as_array_mut()) else {
            continue;
        };
        for part in parts.iter_mut() {
            // Replace any synthetic signature with Vertex-native one
            // (`part.thoughtSignature !== undefined`; key hadir dengan
            // nilai null pun ditimpa sesuai asal).
            if part.get("thoughtSignature").is_some() {
                if let Value::Object(obj) = part {
                    obj.insert(
                        "thoughtSignature".to_string(),
                        Value::from(DEFAULT_THINKING_VERTEX_SIGNATURE),
                    );
                }
            }
            // Strip id from functionCall (`"id" in part.functionCall` dan
            // truthy functionCall).
            if part.get("functionCall").is_some_and(js_truthy) {
                if let Some(fc) = part.get_mut("functionCall") {
                    if let Value::Object(obj) = fc {
                        obj.remove("id");
                    }
                }
            }
            // Strip id from functionResponse.
            if part.get("functionResponse").is_some_and(js_truthy) {
                if let Some(fr) = part.get_mut("functionResponse") {
                    if let Value::Object(obj) = fr {
                        obj.remove("id");
                    }
                }
            }
        }
    }

    body
}

/// OpenAI -> Vertex (Gemini body + post-process Vertex).
/// `credentials` diteruskan JS asal ke `openaiToGeminiRequest`; jalur
/// publik Rust itu tidak membacanya (lihat header file).
pub fn openai_to_vertex_request(
    model: &str,
    body: &Value,
    stream: bool,
    _credentials: Option<&Value>,
) -> Value {
    let gemini = openai_to_gemini_request(model, body, stream);
    post_process_for_vertex(gemini)
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.VERTEX, openaiToVertexRequest, null)`.
pub fn register_openai_vertex_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::VERTEX,
        |model, body, stream, credentials, _opts| {
            openai_to_vertex_request(model, body, stream, credentials)
        },
    );
}
