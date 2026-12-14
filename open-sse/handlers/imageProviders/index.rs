//! Port dari 9router `open-sse/handlers/imageProviders/index.js` — 1:1.
//! Image provider adapter registry.
//!
//! ponytail (bentuk adapter): JS object adapter dengan method opsional
//! (`buildUrl`/`buildHeaders`/`buildBody`/`parseResponse`/`normalize`,
//! flag `useExecutor`/`noAuth`/`async`/`stream`) menjadi enum
//! [`ImageAdapter`] di sini. Pemanggil (`imageGenerationCore`) match pada
//! varian dan memanggil fungsi modul variannya — tidak ada trait object
//! atau vtable. Flag asal diekspos sebagai method (`use_executor()`,
//! `no_auth()`, `is_async()`, `is_stream()`).
//!
//! ponytail (wiring modul): modul-modul adapter dideklarasikan sebagai
//! sibling oleh koordinator (pola registry). Path di bawah memakai jalur
//! crate-root `crate::open_sse_handlers_image_providers_<snake>`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::open_sse_handlers_image_providers_openai::OpenAIAdapter;

/// Adapter image konkret (padanan object JS di tiap file provider).
pub enum ImageAdapter {
    OpenAI(OpenAIAdapter),
    Gemini,
    Codex,
    Sdwebui,
    Comfyui,
    Huggingface(crate::open_sse_handlers_image_providers_huggingface::HuggingFaceAdapter),
    Nanobanana,
    FalAi,
    StabilityAi,
    BlackForestLabs,
    Runwayml,
    CloudflareAi,
    Antigravity,
    MuseWeb,
    ChatgptWeb,
    GeminiWeb,
    GrokWeb,
    VeoAiFreeWeb,
    UcWeb,
}

impl ImageAdapter {
    /// `useExecutor` asal.
    pub fn use_executor(&self) -> bool {
        matches!(
            self,
            ImageAdapter::Antigravity
                | ImageAdapter::MuseWeb
                | ImageAdapter::ChatgptWeb
                | ImageAdapter::GeminiWeb
                | ImageAdapter::GrokWeb
                | ImageAdapter::VeoAiFreeWeb
                | ImageAdapter::UcWeb
        )
    }

    /// `noAuth` asal.
    pub fn no_auth(&self) -> bool {
        matches!(self, ImageAdapter::Sdwebui | ImageAdapter::Comfyui)
    }

    /// `async` asal.
    pub fn is_async(&self) -> bool {
        matches!(
            self,
            ImageAdapter::BlackForestLabs
                | ImageAdapter::Nanobanana
                | ImageAdapter::FalAi
                | ImageAdapter::Runwayml
        )
    }

    /// `stream` asal (codex).
    pub fn is_stream(&self) -> bool {
        matches!(self, ImageAdapter::Codex)
    }

    /// `buildUrl(model, creds, body)` asal — `None` untuk adapter
    /// executor-driven (stub `""` JS sebanding dengan string kosong).
    pub fn build_url(&self, model: &str, creds: &JsonValue, body: &JsonValue) -> Result<String, String> {
        match self {
            ImageAdapter::OpenAI(a) => Ok(a.build_url().unwrap_or_default()),
            ImageAdapter::Gemini => Ok(crate::open_sse_handlers_image_providers_gemini::build_url(model, creds)),
            ImageAdapter::Codex => Ok(crate::open_sse_handlers_image_providers_codex::build_url(model, body)),
            ImageAdapter::Sdwebui => Ok(crate::open_sse_handlers_image_providers_sdwebui::build_url()),
            ImageAdapter::Comfyui => Ok(crate::open_sse_handlers_image_providers_comfyui::build_url()),
            ImageAdapter::Huggingface(a) => a.build_url(model, creds, Some(body)),
            ImageAdapter::Nanobanana => Ok(crate::open_sse_handlers_image_providers_nanobanana::build_url()),
            ImageAdapter::FalAi => Ok(crate::open_sse_handlers_image_providers_fal_ai::build_url(model)),
            ImageAdapter::StabilityAi => Ok(crate::open_sse_handlers_image_providers_stability_ai::build_url(model)),
            ImageAdapter::BlackForestLabs => Ok(crate::open_sse_handlers_image_providers_black_forest_labs::build_url(model)),
            ImageAdapter::Runwayml => Ok(crate::open_sse_handlers_image_providers_runwayml::build_url(model)),
            ImageAdapter::CloudflareAi => crate::open_sse_handlers_image_providers_cloudflare_ai::build_url(model, creds),
            _ => Ok(String::new()),
        }
    }

    /// `buildHeaders(creds, requestBody, model, body)` asal.
    pub fn build_headers(
        &self,
        creds: &JsonValue,
        request_body_is_multipart: bool,
        _model: &str,
        _body: &JsonValue,
    ) -> Vec<(String, String)> {
        match self {
            ImageAdapter::OpenAI(a) => a.build_headers(creds),
            ImageAdapter::Gemini => crate::open_sse_handlers_image_providers_gemini::build_headers(),
            ImageAdapter::Codex => {
                // requestBody dipakai untuk cabang accept; tanpa body di
                // sini pemanggil memakai varian khusus di bawah.
                crate::open_sse_handlers_image_providers_codex::build_headers(creds, None)
            }
            ImageAdapter::Sdwebui => crate::open_sse_handlers_image_providers_sdwebui::build_headers(),
            ImageAdapter::Comfyui => crate::open_sse_handlers_image_providers_comfyui::build_headers(),
            ImageAdapter::Huggingface(a) => a.build_headers(creds),
            ImageAdapter::Nanobanana => crate::open_sse_handlers_image_providers_nanobanana::build_headers(creds),
            ImageAdapter::FalAi => crate::open_sse_handlers_image_providers_fal_ai::build_headers(creds),
            ImageAdapter::StabilityAi => crate::open_sse_handlers_image_providers_stability_ai::build_headers(creds),
            ImageAdapter::BlackForestLabs => crate::open_sse_handlers_image_providers_black_forest_labs::build_headers(creds),
            ImageAdapter::Runwayml => crate::open_sse_handlers_image_providers_runwayml::build_headers(creds),
            ImageAdapter::CloudflareAi => {
                crate::open_sse_handlers_image_providers_cloudflare_ai::build_headers(creds, request_body_is_multipart)
            }
            _ => Vec::new(),
        }
    }

    /// `normalize(parsed, prompt)` asal.
    pub fn normalize(&self, parsed: JsonValue, prompt: &str) -> JsonValue {
        match self {
            ImageAdapter::OpenAI(a) => a.normalize(parsed),
            ImageAdapter::Gemini => crate::open_sse_handlers_image_providers_gemini::normalize(&parsed, prompt),
            ImageAdapter::Codex => crate::open_sse_handlers_image_providers_codex::normalize(parsed),
            ImageAdapter::Sdwebui => crate::open_sse_handlers_image_providers_sdwebui::normalize(&parsed),
            ImageAdapter::Comfyui => crate::open_sse_handlers_image_providers_comfyui::normalize(parsed),
            ImageAdapter::Huggingface(a) => a.normalize(parsed),
            ImageAdapter::Nanobanana => crate::open_sse_handlers_image_providers_nanobanana::normalize(&parsed, prompt),
            ImageAdapter::FalAi => crate::open_sse_handlers_image_providers_fal_ai::normalize(&parsed),
            ImageAdapter::StabilityAi => crate::open_sse_handlers_image_providers_stability_ai::normalize(&parsed),
            ImageAdapter::BlackForestLabs => crate::open_sse_handlers_image_providers_black_forest_labs::normalize(&parsed),
            ImageAdapter::Runwayml => crate::open_sse_handlers_image_providers_runwayml::normalize(&parsed),
            ImageAdapter::CloudflareAi => crate::open_sse_handlers_image_providers_cloudflare_ai::normalize(&parsed),
            ImageAdapter::Antigravity => crate::open_sse_handlers_image_providers_antigravity::normalize(&parsed, prompt),
            _ => parsed,
        }
    }

    /// `binaryResponseHeaders?.(finalBody)` asal (hanya codex).
    pub fn binary_response_headers(&self, final_body: &JsonValue) -> Vec<(String, String)> {
        match self {
            ImageAdapter::Codex => crate::open_sse_handlers_image_providers_codex::binary_response_headers(final_body),
            _ => Vec::new(),
        }
    }
}

/// `ADAPTERS` asal — `openai`/`minimax`/`openrouter`/`recraft`/
/// `vercel-ai-gateway`/`xai`/`sensenova`/`sensenova-intl` memakai
/// `createOpenAIAdapter(id)`.
fn openai_adapter(id: &'static str) -> ImageAdapter {
    ImageAdapter::OpenAI(crate::open_sse_handlers_image_providers_openai::create_open_ai_adapter(id))
}

/// `getImageAdapter(provider)` asal.
pub fn get_image_adapter(provider: &str) -> Option<ImageAdapter> {
    Some(match provider {
        "openai" => openai_adapter("openai"),
        "minimax" => openai_adapter("minimax"),
        "openrouter" => openai_adapter("openrouter"),
        "recraft" => openai_adapter("recraft"),
        "vercel-ai-gateway" => openai_adapter("vercel-ai-gateway"),
        "xai" => openai_adapter("xai"),
        "sensenova" => openai_adapter("sensenova"),
        "sensenova-intl" => openai_adapter("sensenova-intl"),
        "gemini" => ImageAdapter::Gemini,
        "codex" => ImageAdapter::Codex,
        "sdwebui" => ImageAdapter::Sdwebui,
        "comfyui" => ImageAdapter::Comfyui,
        "huggingface" => ImageAdapter::Huggingface(
            crate::open_sse_handlers_image_providers_huggingface::HuggingFaceAdapter::new(),
        ),
        "nanobanana" => ImageAdapter::Nanobanana,
        "antigravity" => ImageAdapter::Antigravity,
        "fal-ai" => ImageAdapter::FalAi,
        "stability-ai" => ImageAdapter::StabilityAi,
        "black-forest-labs" => ImageAdapter::BlackForestLabs,
        "runwayml" => ImageAdapter::Runwayml,
        "cloudflare-ai" => ImageAdapter::CloudflareAi,
        "muse-web" => ImageAdapter::MuseWeb,
        "chatgpt-web" => ImageAdapter::ChatgptWeb,
        "gemini-web" => ImageAdapter::GeminiWeb,
        "grok-web" => ImageAdapter::GrokWeb,
        "veoaifree-web" => ImageAdapter::VeoAiFreeWeb,
        "uc-web" => ImageAdapter::UcWeb,
        _ => return None,
    })
}

/// `isImageProvider(provider)` asal: `provider in ADAPTERS`.
pub fn is_image_provider(provider: &str) -> bool {
    const PROVIDERS: &[&str] = &[
        "openai",
        "minimax",
        "openrouter",
        "recraft",
        "vercel-ai-gateway",
        "xai",
        "sensenova",
        "sensenova-intl",
        "gemini",
        "codex",
        "sdwebui",
        "comfyui",
        "huggingface",
        "nanobanana",
        "antigravity",
        "fal-ai",
        "stability-ai",
        "black-forest-labs",
        "runwayml",
        "cloudflare-ai",
        "muse-web",
        "chatgpt-web",
        "gemini-web",
        "grok-web",
        "veoaifree-web",
        "uc-web",
    ];
    PROVIDERS.contains(&provider)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_lookup_matches_js_map() {
        for p in ["openai", "xai", "gemini", "codex", "fal-ai", "cloudflare-ai", "uc-web", "chatgpt-web"] {
            assert!(is_image_provider(p), "{p}");
            assert!(get_image_adapter(p).is_some(), "{p}");
        }
        assert!(!is_image_provider("unknown-provider"));
        assert!(get_image_adapter("unknown-provider").is_none());
    }

    #[test]
    fn flags_match_js_objects() {
        assert!(get_image_adapter("antigravity").unwrap().use_executor());
        assert!(get_image_adapter("uc-web").unwrap().use_executor());
        assert!(!get_image_adapter("openai").unwrap().use_executor());
        assert!(get_image_adapter("sdwebui").unwrap().no_auth());
        assert!(get_image_adapter("comfyui").unwrap().no_auth());
        assert!(get_image_adapter("fal-ai").unwrap().is_async());
        assert!(get_image_adapter("codex").unwrap().is_stream());
        assert!(!get_image_adapter("gemini").unwrap().is_async());
    }
}
