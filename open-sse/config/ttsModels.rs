//! port dari 9router `open-sse/config/ttsModels.js` — 1:1.

use crate::open_sse_config_google_tts_languages::google_tts_languages as google_tts_languages;

// ── Voice definitions (DRY — reused across providers) ──────────────────────
/// Single voice entry used across all TTS providers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Voice {
    /// Voice identifier (e.g. "alloy", "zephyr")
    pub id: &'static str,
    /// Voice display name
    pub name: &'static str,
    /// Always "tts" for these config entries
    pub type_: &'static str,
}

// 9 voices for tts-1 / tts-1-hd
pub const VOICES_STANDARD: &[Voice] = &[
    Voice { id: "alloy", name: "Alloy", type_: "tts" },
    Voice { id: "ash", name: "Ash", type_: "tts" },
    Voice { id: "coral", name: "Coral", type_: "tts" },
    Voice { id: "echo", name: "Echo", type_: "tts" },
    Voice { id: "fable", name: "Fable", type_: "tts" },
    Voice { id: "nova", name: "Nova", type_: "tts" },
    Voice { id: "onyx", name: "Onyx", type_: "tts" },
    Voice { id: "sage", name: "Sage", type_: "tts" },
    Voice { id: "shimmer", name: "Shimmer", type_: "tts" },
];

// 13 voices for gpt-4o-mini-tts
pub const VOICES_FULL: &[Voice] = &[
    Voice { id: "alloy", name: "Alloy", type_: "tts" },
    Voice { id: "ash", name: "Ash", type_: "tts" },
    Voice { id: "ballad", name: "Ballad", type_: "tts" },
    Voice { id: "cedar", name: "Cedar", type_: "tts" },
    Voice { id: "coral", name: "Coral", type_: "tts" },
    Voice { id: "echo", name: "Echo", type_: "tts" },
    Voice { id: "fable", name: "Fable", type_: "tts" },
    Voice { id: "marin", name: "Marin", type_: "tts" },
    Voice { id: "nova", name: "Nova", type_: "tts" },
    Voice { id: "onyx", name: "Onyx", type_: "tts" },
    Voice { id: "sage", name: "Sage", type_: "tts" },
    Voice { id: "shimmer", name: "Shimmer", type_: "tts" },
    Voice { id: "verse", name: "Verse", type_: "tts" },
];

// Gemini prebuilt voices (30 voices, multi-language auto-detect)
pub const GEMINI_VOICES: &'static [Voice] = &[
    Voice { id: "Zephyr", name: "Zephyr", type_: "tts" },
    Voice { id: "Puck", name: "Puck", type_: "tts" },
    Voice { id: "Charon", name: "Charon", type_: "tts" },
    Voice { id: "Kore", name: "Kore", type_: "tts" },
    Voice { id: "Fenrir", name: "Fenrir", type_: "tts" },
    Voice { id: "Leda", name: "Leda", type_: "tts" },
    Voice { id: "Orus", name: "Orus", type_: "tts" },
    Voice { id: "Aoede", name: "Aoede", type_: "tts" },
    Voice { id: "Callirrhoe", name: "Callirrhoe", type_: "tts" },
    Voice { id: "Autonoe", name: "Autonoe", type_: "tts" },
    Voice { id: "Enceladus", name: "Enceladus", type_: "tts" },
    Voice { id: "Iapetus", name: "Iapetus", type_: "tts" },
    Voice { id: "Umbriel", name: "Umbriel", type_: "tts" },
    Voice { id: "Algieba", name: "Algieba", type_: "tts" },
    Voice { id: "Despina", name: "Despina", type_: "tts" },
    Voice { id: "Erinome", name: "Erinome", type_: "tts" },
    Voice { id: "Algenib", name: "Algenib", type_: "tts" },
    Voice { id: "Rasalgethi", name: "Rasalgethi", type_: "tts" },
    Voice { id: "Laomedeia", name: "Laomedeia", type_: "tts" },
    Voice { id: "Achernar", name: "Achernar", type_: "tts" },
    Voice { id: "Alnilam", name: "Alnilam", type_: "tts" },
    Voice { id: "Schedar", name: "Schedar", type_: "tts" },
    Voice { id: "Gacrux", name: "Gacrux", type_: "tts" },
    Voice { id: "Pulcherrima", name: "Pulcherrima", type_: "tts" },
    Voice { id: "Achird", name: "Achird", type_: "tts" },
    Voice { id: "Zubenelgenubi", name: "Zubenelgenubi", type_: "tts" },
    Voice { id: "Vindemiatrix", name: "Vindemiatrix", type_: "tts" },
    Voice { id: "Sadachbia", name: "Sadachbia", type_: "tts" },
    Voice { id: "Sadaltager", name: "Sadaltager", type_: "tts" },
    Voice { id: "Sulafat", name: "Sulafat", type_: "tts" },
];

// Xiaomi MiMo preset voices
pub const MIMO_VOICES: &'static [Voice] = &[
    Voice { id: "mimo_default", name: "mimo_default", type_: "tts" },
    Voice { id: "冰糖", name: "冰糖", type_: "tts" },
    Voice { id: "茉莉", name: "茉莉", type_: "tts" },
    Voice { id: "苏打", name: "苏打", type_: "tts" },
    Voice { id: "白桦", name: "白桦", type_: "tts" },
    Voice { id: "Mia", name: "Mia", type_: "tts" },
    Voice { id: "Chloe", name: "Chloe", type_: "tts" },
    Voice { id: "Milo", name: "Milo", type_: "tts" },
    Voice { id: "Dean", name: "Dean", type_: "tts" },
];

// Gradium Phonon voices supported natively by Ollama
pub const PHONON_VOICES_FULL: &'static [Voice] = &[
    Voice { id: "default", name: "Default (Neutral)", type_: "tts" },
    Voice { id: "Zoey", name: "Zoey (US Female)", type_: "tts" },
    Voice { id: "Juniper", name: "Juniper (US Female)", type_: "tts" },
    Voice { id: "Everly", name: "Everly (US Female)", type_: "tts" },
    Voice { id: "Harper", name: "Harper (US Female)", type_: "tts" },
    Voice { id: "Hadley", name: "Hadley (US Female)", type_: "tts" },
    Voice { id: "Delia", name: "Delia (US Female)", type_: "tts" },
    Voice { id: "Easton", name: "Easton (US Male)", type_: "tts" },
    Voice { id: "Micah", name: "Micah (US Male)", type_: "tts" },
    Voice { id: "Trevor", name: "Trevor (US Male)", type_: "tts" },
    Voice { id: "Russell", name: "Russell (US Male)", type_: "tts" },
    Voice { id: "Preston", name: "Preston (US Male)", type_: "tts" },
    Voice { id: "Miles", name: "Miles (US Male)", type_: "tts" },
    Voice { id: "Maeve", name: "Maeve (UK Female)", type_: "tts" },
    Voice { id: "Freya", name: "Freya (UK Female)", type_: "tts" },
    Voice { id: "Pippa", name: "Pippa (UK Female)", type_: "tts" },
    Voice { id: "Elodie-Rose", name: "Elodie-Rose (UK Female)", type_: "tts" },
    Voice { id: "Imogen", name: "Imogen (UK Female)", type_: "tts" },
    Voice { id: "Lottie", name: "Lottie (UK Female)", type_: "tts" },
    Voice { id: "Bryony", name: "Bryony (UK Female)", type_: "tts" },
    Voice { id: "Alfie", name: "Alfie (UK Male)", type_: "tts" },
    Voice { id: "Hugh", name: "Hugh (UK Male)", type_: "tts" },
    Voice { id: "Edwin", name: "Edwin (UK Male)", type_: "tts" },
    Voice { id: "Spencer", name: "Spencer (UK Male)", type_: "tts" },
    Voice { id: "Toby", name: "Toby (UK Male)", type_: "tts" },
    Voice { id: "Teddy", name: "Teddy (UK Male)", type_: "tts" },
    Voice { id: "Azgorath", name: "Azgorath (Character)", type_: "tts" },
    Voice { id: "Captain Silas Blackwater", name: "Captain Silas (Character)", type_: "tts" },
    Voice { id: "Fairy Godmother", name: "Fairy Godmother (Character)", type_: "tts" },
    Voice { id: "Fennick the Young Elf", name: "Fennick Elf (Character)", type_: "tts" },
    Voice { id: "Grub the Ogre", name: "Grub the Ogre (Character)", type_: "tts" },
    Voice { id: "Master Aldric", name: "Master Aldric (Character)", type_: "tts" },
    Voice { id: "Morwenna of the Deep", name: "Morwenna of the Deep (Character)", type_: "tts" },
    Voice { id: "Old Mortlake", name: "Old Mortlake (Character)", type_: "tts" },
    Voice { id: "Sir Bramwell", name: "Sir Bramwell (Character)", type_: "tts" },
    Voice { id: "The Snow Queen", name: "Snow Queen (Character)", type_: "tts" },
    Voice { id: "The Thing Under the Stairs", name: "Thing Under Stairs (Character)", type_: "tts" },
    Voice { id: "Vyrmathrax the Ancient", name: "Vyrmathrax the Ancient (Character)", type_: "tts" },
];

pub const PHONON_DEFAULT_VOICE: Voice = Voice {
    id: "default",
    name: "Default",
    type_: "tts",
};

// ── TTS Config (config-driven, single source of truth) ─────────────────────
// Voice IDs advertised by OpenRouter's speech models API.
pub const OPENROUTER_ELEVENLABS_VOICES: &'static [&str] = &[
    "george", "sarah", "adam", "alice", "bella", "bill", "brian", "callum",
    "charlie", "chris", "daniel", "eric", "harry", "jessica", "laura", "liam",
    "lily", "matilda", "river", "roger", "will",
];

/// Configuration for a single TTS model.
#[derive(Clone, Copy)]
pub struct TtsModel {
    /// Model identifier (e.g. "gpt-4o-mini-tts", "tts-1")
    pub id: &'static str,
    /// Model display name
    pub name: &'static str,
    /// Always "tts"
    pub type_: &'static str,
}

/// Full configuration for a TTS provider.
#[derive(Clone, Copy)]
pub struct TtsModelConfig {
    /// List of available models
    pub models: &'static [TtsModel],
    /// Available voices for the model
    pub voices: &'static [Voice],
    /// Fallback/all voices for the provider
    pub all_voices: &'static [Voice],
}

/// Pre-configured TTS model configs for known providers.
/// This is the Rust equivalent of the JS `TTS_MODELS_CONFIG` object.
#[derive(Clone)]
pub struct TtsModelsConfig {
    /// Config entries keyed by provider name
    pub entries: &'static [(&'static str, TtsModelConfig)],
}

// Pre-initialized config (simulated at module level)
static OPENAI_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    models: &[
        TtsModel { id: "gpt-4o-mini-tts", name: "GPT-4o Mini TTS", type_: "tts" },
        TtsModel { id: "tts-1-hd", name: "TTS-1 HD", type_: "tts" },
        TtsModel { id: "tts-1", name: "TTS-1", type_: "tts" },
    ],
    voices: &VOICES_STANDARD,
    all_voices: &VOICES_FULL,
};

static OPENROUTER_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    models: &[
        TtsModel { id: "openai/gpt-4o-mini-tts", name: "GPT-4o Mini TTS", type_: "tts" },
        TtsModel { id: "openai/tts-1-hd", name: "TTS-1 HD", type_: "tts" },
        TtsModel { id: "openai/tts-1", name: "TTS-1", type_: "tts" },
    ],
    // JS voices per-model: gpt-4o-mini-tts=VOICES_FULL, tts-1*=VOICES_STANDARD;
    // slice tunggal port ini memakai FULL (allVoices) — first_voice sama.
    voices: &VOICES_FULL,
    all_voices: &VOICES_FULL,
};

static GEMINI_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    models: &[
        TtsModel { id: "gemini-3.1-flash-tts-preview", name: "Gemini 3.1 Flash TTS", type_: "tts" },
        TtsModel { id: "gemini-2.5-flash-preview-tts", name: "Gemini 2.5 Flash TTS", type_: "tts" },
        TtsModel { id: "gemini-2.5-pro-preview-tts", name: "Gemini 2.5 Pro TTS", type_: "tts" },
    ],
    voices: &GEMINI_VOICES,
    all_voices: &GEMINI_VOICES,
};

static ELEVENLABS_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    // GA models only (ids per elevenlabs docs); voices come from API.
    models: &[
        TtsModel { id: "eleven_v4", name: "Eleven v4 (Best quality)", type_: "tts" },
        TtsModel { id: "eleven_v4_turbo", name: "Eleven v4 Turbo (Realtime)", type_: "tts" },
        TtsModel { id: "eleven_flash_v2_5", name: "Flash v2.5 (Fastest, cheap)", type_: "tts" },
        TtsModel { id: "eleven_flash_v2", name: "Flash v2 (English)", type_: "tts" },
        TtsModel { id: "eleven_multilingual_v2", name: "Multilingual v2 (Stable)", type_: "tts" },
        TtsModel { id: "eleven_v3", name: "Eleven v3 (Previous gen)", type_: "tts" },
    ],
    voices: &[],
    all_voices: &[],
};

static XIAOMI_MIMO_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    models: &[TtsModel { id: "mimo-v2.5-tts", name: "MiMo V2.5 TTS", type_: "tts" }],
    voices: &MIMO_VOICES,
    all_voices: &MIMO_VOICES,
};

static PHONON_TTS_CONFIG: TtsModelConfig = TtsModelConfig {
    models: &[
        TtsModel { id: "phonon:latest", name: "Phonon (Latest)", type_: "tts" },
        TtsModel { id: "phonon", name: "Phonon", type_: "tts" },
        TtsModel { id: "phonon:multilingual", name: "Phonon Multilingual", type_: "tts" },
        TtsModel { id: "phonon:40m-multilingual", name: "Phonon 40M Multilingual", type_: "tts" },
        TtsModel { id: "phonon:en", name: "Phonon English", type_: "tts" },
        TtsModel { id: "phonon:31m-en", name: "Phonon 31M English", type_: "tts" },
        TtsModel { id: "phonon:40m-en", name: "Phonon 40M English", type_: "tts" },
        TtsModel { id: "phonon:de", name: "Phonon German", type_: "tts" },
        TtsModel { id: "phonon:40m-de", name: "Phonon 40M German", type_: "tts" },
        TtsModel { id: "phonon:es", name: "Phonon Spanish", type_: "tts" },
        TtsModel { id: "phonon:40m-es", name: "Phonon 40M Spanish", type_: "tts" },
        TtsModel { id: "phonon:fr", name: "Phonon French", type_: "tts" },
        TtsModel { id: "phonon:40m-fr", name: "Phonon 40M French", type_: "tts" },
        TtsModel { id: "phonon:pt", name: "Phonon Portuguese", type_: "tts" },
        TtsModel { id: "phonon:40m-pt", name: "Phonon 40M Portuguese", type_: "tts" },
    ],
    voices: &PHONON_VOICES_FULL,
    all_voices: &PHONON_VOICES_FULL,
};

// Public API - exposed config entries
pub const TTS_MODELS_CONFIG: TtsModelsConfig = TtsModelsConfig {
    entries: &[
        ("openai", OPENAI_TTS_CONFIG),
        ("openrouter", OPENROUTER_TTS_CONFIG),
        ("gemini", GEMINI_TTS_CONFIG),
        ("elevenlabs", ELEVENLABS_TTS_CONFIG),
        ("xiaomi-mimo", XIAOMI_MIMO_TTS_CONFIG),
        ("ollama-local", PHONON_TTS_CONFIG),
    ],
};

/// Get voices for a specific model from a provider.
pub fn get_tts_voices_for_model(provider: &str, model_id: &str) -> Option<&'static [Voice]> {
    let (_, cfg) = TTS_MODELS_CONFIG.entries.iter().find(|(id, _)| *id == provider)?;
    // JS: `cfg.voices[modelId] || cfg.allVoices || null` — port ini menyimpan
    // satu slice voices per provider (tanpa per-model map), jadi ekuivalennya
    // `cfg.voices` bila model dikenal, selain itu `cfg.all_voices`.
    if cfg.models.iter().any(|m| m.id == model_id) {
        Some(cfg.voices)
    } else if !cfg.all_voices.is_empty() {
        Some(cfg.all_voices)
    } else {
        None
    }
}

/// Build flat entries for PROVIDER_MODELS backward compat
pub fn build_tts_provider_models() -> Vec<(&'static str, &'static [TtsModel])> {
    TTS_MODELS_CONFIG.entries.iter()
        .map(|(provider, cfg)| (*provider, cfg.models))
        .collect()
}

pub fn module_name() -> &'static str {
    "open-sse/config/ttsModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voices_standard_not_empty() {
        assert!(!VOICES_STANDARD.is_empty());
        assert_eq!(VOICES_STANDARD.len(), 9);
    }

    #[test]
    fn test_voices_full_not_empty() {
        assert!(!VOICES_FULL.is_empty());
        assert_eq!(VOICES_FULL.len(), 13);
    }

    #[test]
    fn test_openrouter_elevenlabs_voices_not_empty() {
        assert!(!OPENROUTER_ELEVENLABS_VOICES.is_empty());
        assert_eq!(OPENROUTER_ELEVENLABS_VOICES.len(), 21);
    }

    #[test]
    fn test_tts_models_config_has_entries() {
        assert!(TTS_MODELS_CONFIG.entries.len() >= 1);
    }
}
