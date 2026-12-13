//! Name-based vision detection — port dari 9router `open-sse/providers/visionPatterns.js` (42 baris).
//!
//! Last resort saat katalog maupun tabel capabilities tidak mengenal model:
//! vendor menaruh modalitas di id (`qwen3-vl-plus`, `glm-4.6v`,
//! `deepseek-v4-flash-vision-exp`), jadi model custom/baru tetap menerima
//! gambar alih-alih dibuang diam-diam. Hanya pernah menyalakan vision ON —
//! tidak pernah mematikannya. Regex JS diterjemahkan 1:1 ke pemeriksaan
//! substring/batas kata manual; urutan cek (NOT_VISION dulu) dipertahankan.

const SEP_MSG: &str = "[-_/:.]";

fn is_sep(c: char) -> bool {
    matches!(c, '-' | '_' | '/' | ':' | '.')
}

/// `(^|SEP)word(SEP|$)` — kata utuh diapit pemisah atau ujung string.
fn has_bounded_word(chars: &[char], word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    if w.is_empty() || w.len() > chars.len() {
        return false;
    }
    (0..=chars.len() - w.len()).any(|i| {
        chars[i..i + w.len()] == w[..]
            && (i == 0 || is_sep(chars[i - 1]))
            && (i + w.len() == chars.len() || is_sep(chars[i + w.len()]))
    })
}

/// `(^|SEP)word` — tanpa syarat batas akhir (cabang llava/dll di JS).
fn has_boundary_prefixed_word(chars: &[char], word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    if w.is_empty() || w.len() > chars.len() {
        return false;
    }
    (0..=chars.len() - w.len())
        .any(|i| chars[i..i + w.len()] == w[..] && (i == 0 || is_sep(chars[i - 1])))
}

/// `gen[0-9]_image` — image-gen tanpa batas kata.
fn has_gen_digit_image(chars: &[char]) -> bool {
    if chars.len() < 10 {
        return false;
    }
    (0..=chars.len() - 10).any(|i| {
        chars[i] == 'g'
            && chars[i + 1] == 'e'
            && chars[i + 2] == 'n'
            && chars[i + 3].is_ascii_digit()
            && chars[i + 4] == '_'
            && chars[i + 5] == 'i'
            && chars[i + 6] == 'm'
            && chars[i + 7] == 'a'
            && chars[i + 8] == 'g'
            && chars[i + 9] == 'e'
    })
}

/// `[0-9]\.[0-9]+v(SEP|$)` — varian vision berdigit-titik-digit-v (glm-4.6v).
/// Cabang digit-v mensyaratkan titik versi, supaya `gpt-4v` yang tidak pernah
/// rilis tidak bisa cocok.
fn has_digit_dot_digits_v(chars: &[char]) -> bool {
    for i in 0..chars.len() {
        if !chars[i].is_ascii_digit() || chars.get(i + 1) != Some(&'.') {
            continue;
        }
        let mut j = i + 2;
        if j >= chars.len() || !chars[j].is_ascii_digit() {
            continue;
        }
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j < chars.len() && chars[j] == 'v' && (j + 1 == chars.len() || is_sep(chars[j + 1])) {
            return true;
        }
    }
    false
}

/// `(^|SEP)glm-[0-9]+v(SEP|$)` — glm-5v-turbo, glm-46v.
fn has_glm_digit_v(chars: &[char]) -> bool {
    const PAT: [char; 4] = ['g', 'l', 'm', '-'];
    if chars.len() < PAT.len() {
        return false;
    }
    for i in 0..=chars.len() - PAT.len() {
        if chars[i..i + PAT.len()] != PAT[..] || !(i == 0 || is_sep(chars[i - 1])) {
            continue;
        }
        let mut j = i + PAT.len();
        if j >= chars.len() || !chars[j].is_ascii_digit() {
            continue;
        }
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j < chars.len() && chars[j] == 'v' && (j + 1 == chars.len() || is_sep(chars[j + 1])) {
            return true;
        }
    }
    false
}

/// Does this model id look like a vision model? Name signal only.
/// Cermin `looksLikeVisionModel` JS.
pub fn looks_like_vision_model(model: &str) -> bool {
    if model.is_empty() {
        return false;
    }
    let id = model.to_lowercase();
    let chars: Vec<char> = id.chars().collect();

    // NOT_VISION — image generation, video generation, dan model non-chat
    // juga membawa kata-kata ini, tapi tidak menerima input gambar. Dicek
    // PERTAMA supaya tidak pernah cocok. Pemisah: [-_/:.]
    let _ = SEP_MSG;
    if ["image", "img"].iter().any(|w| has_bounded_word(&chars, w)) {
        return false;
    }
    const NOT_VISION_SUBSTRINGS: &[&str] = &[
        "stable-image", "nanobanana", "imagine", "t2v", "i2v", "flux", "dall", "sdxl",
        "diffusion", "embed", "rerank", "guard", "moderation", "tts", "stt", "whisper",
        "voice", "speech", "audio",
    ];
    if NOT_VISION_SUBSTRINGS.iter().any(|w| id.contains(w)) {
        return false;
    }
    if has_gen_digit_image(&chars) {
        return false;
    }

    // Kata modalitas eksplisit + sufiks "<digit>v" khas varian vision.
    if ["vision", "vl", "vlm", "multimodal", "omni", "visual"]
        .iter()
        .any(|w| has_bounded_word(&chars, w))
    {
        return true;
    }
    if has_digit_dot_digits_v(&chars) || has_glm_digit_v(&chars) {
        return true;
    }
    ["llava", "pixtral", "internvl", "cogvlm", "minicpm-v", "moondream", "idefics", "fuyu"]
        .iter()
        .any(|w| has_boundary_prefixed_word(&chars, w))
}

#[cfg(test)]
mod tests {
    use super::looks_like_vision_model;

    #[test]
    fn vision_names_match() {
        assert!(looks_like_vision_model("qwen3-vl-plus"));
        assert!(looks_like_vision_model("glm-4.6v"));
        assert!(looks_like_vision_model("glm-5v-turbo"));
        assert!(looks_like_vision_model("deepseek-v4-flash-vision-exp"));
        assert!(looks_like_vision_model("llava-1.5-7b"));
        assert!(looks_like_vision_model("minicpm-v-2"));
        assert!(looks_like_vision_model("some-omni-model"));
        assert!(!looks_like_vision_model(""));
    }

    #[test]
    fn not_vision_never_matches() {
        // Cabang digit-v butuh titik versi: gpt-4v tidak pernah rilis.
        assert!(!looks_like_vision_model("gpt-4v"));
        assert!(!looks_like_vision_model("stable-diffusion-xl"));
        assert!(!looks_like_vision_model("flux-1-dev"));
        assert!(!looks_like_vision_model("some-image-model"));
        assert!(!looks_like_vision_model("whisper-large-v3"));
        assert!(!looks_like_vision_model("text-embedding-3"));
        assert!(!looks_like_vision_model("claude-opus-4-8"));
    }
}
