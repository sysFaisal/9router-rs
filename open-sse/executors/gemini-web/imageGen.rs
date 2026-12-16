//! Port dari 9router `open-sse/executors/gemini-web/imageGen.js` (119 baris).
//!
//! `buildImagePrompt` murni dipertahankan. Jalur DOM Playwright
//! (`readImageState`/`fetchImageAsBase64`/`waitForGeminiImage`) fail-closed:
//! tanpa padanan Playwright, hasil yang sama dengan cabang catch asal
//! (state kosong) / error eksplisit — tidak pernah sukses palsu.
//!
//! ponytail: script `READ_IMAGE_STATE` + in-page fetch/canvas asal
//! dipertahankan verbatim sebagai konstanta; saat browserPool diport,
//! jalankan lewat `page.evaluate` apa adanya.

#![allow(dead_code)]

/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 1000;
/// `IMAGE_TIMEOUT_MS` asal.
pub const IMAGE_TIMEOUT_MS: u64 = 120000;
/// `FIRST_TOKEN_TIMEOUT_MS` asal.
pub const FIRST_TOKEN_TIMEOUT_MS: u64 = 30000;
/// `MIN_IMAGE_EDGE` asal.
pub const MIN_IMAGE_EDGE: u64 = 100;

/// `READ_IMAGE_STATE` asal — verbatim.
pub const READ_IMAGE_STATE: &str = r#"(() => {
  const msgs = [...document.querySelectorAll('model-response, message-content')];
  const last = msgs.length ? msgs[msgs.length - 1] : null;
  const imgs = last
    ? [...last.querySelectorAll('img')].map((i) => ({
        src: i.currentSrc || i.src || '',
        w: i.naturalWidth || 0,
        h: i.naturalHeight || 0,
      }))
    : [];
  return {
    count: msgs.length,
    generating: !!document.querySelector('[data-test-id="thinking-overlay-content"], button[aria-label*="Stop" i]'),
    images: imgs.filter((i) => i.src && !i.src.includes('gstatic') && i.w > 0),
  };
})()"#;

/// Satu gambar dalam `READ_IMAGE_STATE` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageStateItem {
    pub src: String,
    pub w: u64,
    pub h: u64,
}

/// State `readImageState` asal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImageState {
    pub count: usize,
    pub generating: bool,
    pub images: Vec<ImageStateItem>,
}

/// Hasil `waitForGeminiImage` asal: `{b64, mime, width, height}`.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedImage {
    pub b64: String,
    pub mime: String,
    pub width: u64,
    pub height: u64,
}

/// `buildImagePrompt(prompt, size)` asal.
pub fn build_image_prompt(prompt: &str, size: Option<&str>) -> String {
    let hints = match size {
        Some(s) if !s.is_empty() => format!(" (aspect ratio {s})"),
        _ => String::new(),
    };
    format!("Generate an image{hints}: {prompt}")
}

/// `readImageState(page)` asal — fail-closed: fallback catch asal.
pub async fn read_image_state() -> ImageState {
    // ponytail: page.evaluate belum tersedia.
    ImageState::default()
}

/// Filter `ready` asal: `i.w >= MIN_IMAGE_EDGE`.
pub fn ready_images(state: &ImageState) -> Vec<ImageStateItem> {
    state
        .images
        .iter()
        .filter(|i| {
            i.w >= MIN_IMAGE_EDGE && !i.src.is_empty() && !i.src.contains("gstatic") && i.w > 0
        })
        .cloned()
        .collect()
}

/// `waitForGeminiImage(page, {signal})` asal — fail-closed tanpa Playwright.
pub async fn wait_for_gemini_image() -> Result<GeneratedImage, String> {
    // ponytail: butuh page/DOM; executor berhenti di akuisisi browser.
    Err("Request aborted".to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/imageGen.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_prompt() {
        assert_eq!(
            build_image_prompt("a cat", None),
            "Generate an image: a cat"
        );
        assert_eq!(
            build_image_prompt("a cat", Some("16:9")),
            "Generate an image (aspect ratio 16:9): a cat"
        );
    }

    #[test]
    fn ready_filter() {
        let st = ImageState {
            count: 1,
            generating: false,
            images: vec![
                ImageStateItem {
                    src: "blob:x".into(),
                    w: 1024,
                    h: 572,
                },
                ImageStateItem {
                    src: "https://gstatic.com/a.png".into(),
                    w: 500,
                    h: 500,
                },
                ImageStateItem {
                    src: "blob:y".into(),
                    w: 50,
                    h: 50,
                },
            ],
        };
        let ready = ready_images(&st);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].w, 1024);
    }
}
