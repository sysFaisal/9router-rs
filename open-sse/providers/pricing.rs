//! Pricing — port penuh dari 9router `open-sse/providers/pricing.js`.
//!
//! Katalog harga ($/1M tokens), urutan fallback sama persis upstream:
//!   1. PROVIDER_PRICING[provider][model] — override provider
//!   2. FREE_MODEL_NAMESPACES ("cline-free/") — $0
//!   3. MODEL_PRICING[baseModel] / MODEL_PRICING[model]
//!   4. PATTERN_PRICING (glob, first match wins)
//!
//! ponytail: tanpa phf (bukan dep) dan tanpa HashMap statis — lookup adalah
//! linear scan atas slice const; ~250+110 entri, biaya diabaikan terhadap
//! panggilan upstream. Urutan array = urutan file JS (PATTERN penting).
//! Field harga opsional (`Option<f64>`): upstream punya entri parsial (mis.
//! tokenrouter tanpa `cache_creation`; JS `undefined`/`0` falsy di
//! calculateCostFromTokens — lihat fallback `||` di sana). `None` = tidak ada
//! di JS. Tidak ada `Infinity`/`NaN` di tabel upstream.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pricing {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached: Option<f64>,
    pub reasoning: Option<f64>,
    pub cache_creation: Option<f64>,
}

impl Pricing {
    pub const fn new(
        input: f64,
        output: f64,
        cached: f64,
        reasoning: f64,
        cache_creation: f64,
    ) -> Self {
        Self {
            input: Some(input),
            output: Some(output),
            cached: Some(cached),
            reasoning: Some(reasoning),
            cache_creation: Some(cache_creation),
        }
    }
}

/// `ZERO_PRICING` asal.
pub const ZERO_PRICING: Pricing = Pricing::new(0.0, 0.0, 0.0, 0.0, 0.0);

/// `FREE_MODEL_NAMESPACES` asal.
pub const FREE_MODEL_NAMESPACES: &[&str] = &["cline-free/"];

/// True bila model di namespace $0. Cermin `isFreeModel`.
pub fn is_free_model(model: &str) -> bool {
    if model.is_empty() {
        return false;
    }
    let lower = model.to_lowercase();
    FREE_MODEL_NAMESPACES.iter().any(|ns| lower.starts_with(ns))
}

/// `MODEL_PRICING` asal (134 entri).
pub static MODEL_PRICING: &[(&str, Pricing)] = &[
    (
        "claude-opus-4-6",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(25.00),
            cache_creation: Some(6.25),
        },
    ),
    (
        "claude-opus-4-5-20251101",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(25.00),
            cache_creation: Some(6.25),
        },
    ),
    (
        "claude-sonnet-4-6",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.75),
        },
    ),
    (
        "claude-sonnet-4-5-20250929",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.75),
        },
    ),
    (
        "claude-haiku-4-5-20251001",
        Pricing {
            input: Some(1.00),
            output: Some(5.00),
            cached: Some(0.10),
            reasoning: Some(5.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "claude-sonnet-4-20250514",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(1.50),
            reasoning: Some(15.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "claude-opus-4-20250514",
        Pricing {
            input: Some(15.00),
            output: Some(25.00),
            cached: Some(7.50),
            reasoning: Some(112.50),
            cache_creation: Some(15.00),
        },
    ),
    (
        "claude-3-5-sonnet-20241022",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(1.50),
            reasoning: Some(15.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "claude-haiku-4.5",
        Pricing {
            input: Some(0.50),
            output: Some(2.50),
            cached: Some(0.05),
            reasoning: Some(3.75),
            cache_creation: Some(0.50),
        },
    ),
    (
        "claude-opus-4.1",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(37.50),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-4.5",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(37.50),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-4.6",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(37.50),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-sonnet-4",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(22.50),
            cache_creation: Some(3.00),
        },
    ),
    (
        "claude-sonnet-4.5",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(22.50),
            cache_creation: Some(3.00),
        },
    ),
    (
        "claude-sonnet-4.6",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(22.50),
            cache_creation: Some(3.00),
        },
    ),
    (
        "claude-opus-4-5-thinking",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(37.50),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-4-6-thinking",
        Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(37.50),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5-thinking",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5-max",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5-high",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5-medium",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-opus-5-5-low",
        Pricing {
            input: Some(4.00),
            output: Some(20.00),
            cached: Some(0.20),
            reasoning: Some(20.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "claude-fable-5-2",
        Pricing {
            input: Some(8.00),
            output: Some(40.00),
            cached: Some(0.20),
            reasoning: Some(40.00),
            cache_creation: Some(10.00),
        },
    ),
    (
        "claude-fable-5-1",
        Pricing {
            input: Some(10.00),
            output: Some(50.00),
            cached: Some(1.00),
            reasoning: Some(50.00),
            cache_creation: Some(12.50),
        },
    ),
    (
        "claude-fable-5",
        Pricing {
            input: Some(10.00),
            output: Some(50.00),
            cached: Some(1.00),
            reasoning: Some(50.00),
            cache_creation: Some(12.50),
        },
    ),
    (
        "claude-haiku-5-5",
        Pricing {
            input: Some(0.10),
            output: Some(0.50),
            cached: Some(0.01),
            reasoning: Some(0.50),
            cache_creation: Some(0.125),
        },
    ),
    (
        "claude-sonnet-5-5",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5-5-thinking",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5-5-max",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5-5-high",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5-5-medium",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5-5-low",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "claude-sonnet-5",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-3.5-turbo",
        Pricing {
            input: Some(0.50),
            output: Some(1.50),
            cached: Some(0.25),
            reasoning: Some(2.25),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gpt-4",
        Pricing {
            input: Some(2.50),
            output: Some(10.00),
            cached: Some(1.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-4-turbo",
        Pricing {
            input: Some(10.00),
            output: Some(30.00),
            cached: Some(5.00),
            reasoning: Some(45.00),
            cache_creation: Some(10.00),
        },
    ),
    (
        "gpt-4o",
        Pricing {
            input: Some(2.50),
            output: Some(10.00),
            cached: Some(1.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-4o-mini",
        Pricing {
            input: Some(0.15),
            output: Some(0.60),
            cached: Some(0.075),
            reasoning: Some(0.90),
            cache_creation: Some(0.15),
        },
    ),
    (
        "gpt-4.1",
        Pricing {
            input: Some(2.50),
            output: Some(10.00),
            cached: Some(1.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-5",
        Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "gpt-5-mini",
        Pricing {
            input: Some(0.25),
            output: Some(2.00),
            cached: Some(0.125),
            reasoning: Some(2.00),
            cache_creation: Some(0.25),
        },
    ),
    (
        "gpt-5-codex",
        Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "gpt-5.1",
        Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "gpt-5.1-codex",
        Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "gpt-5.1-codex-mini",
        Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    ),
    (
        "gpt-5.1-codex-mini-high",
        Pricing {
            input: Some(2.00),
            output: Some(8.00),
            cached: Some(1.00),
            reasoning: Some(12.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "gpt-5.1-codex-max",
        Pricing {
            input: Some(8.00),
            output: Some(32.00),
            cached: Some(4.00),
            reasoning: Some(48.00),
            cache_creation: Some(8.00),
        },
    ),
    (
        "gpt-5.2",
        Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    ),
    (
        "gpt-5.2-codex",
        Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    ),
    (
        "gpt-5.3-codex",
        Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    ),
    (
        "gpt-5.3-codex-spark",
        Pricing {
            input: Some(3.00),
            output: Some(12.00),
            cached: Some(0.30),
            reasoning: Some(12.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "gpt-5.6",
        Pricing {
            input: Some(2.50),
            output: Some(15.00),
            cached: Some(0.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-5.6-luna",
        Pricing {
            input: Some(1.00),
            output: Some(6.00),
            cached: Some(0.10),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "gpt-5.6-terra",
        Pricing {
            input: Some(2.50),
            output: Some(15.00),
            cached: Some(0.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-5.6-sol",
        Pricing {
            input: Some(5.00),
            output: Some(30.00),
            cached: Some(0.50),
            reasoning: Some(30.00),
            cache_creation: Some(5.00),
        },
    ),
    (
        "gpt-6-astra",
        Pricing {
            input: Some(10.00),
            output: Some(50.00),
            cached: Some(1.00),
            reasoning: Some(50.00),
            cache_creation: Some(12.50),
        },
    ),
    (
        "gpt-6.1-sol",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.10),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-6.1-terra",
        Pricing {
            input: Some(1.00),
            output: Some(5.00),
            cached: Some(0.05),
            reasoning: Some(5.00),
            cache_creation: Some(1.25),
        },
    ),
    (
        "gpt-6-sol",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.50),
        },
    ),
    (
        "gpt-6-luna",
        Pricing {
            input: Some(0.10),
            output: Some(0.50),
            cached: Some(0.01),
            reasoning: Some(0.50),
            cache_creation: Some(0.125),
        },
    ),
    (
        "o1",
        Pricing {
            input: Some(15.00),
            output: Some(60.00),
            cached: Some(7.50),
            reasoning: Some(90.00),
            cache_creation: Some(15.00),
        },
    ),
    (
        "o1-mini",
        Pricing {
            input: Some(3.00),
            output: Some(12.00),
            cached: Some(1.50),
            reasoning: Some(18.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "gemini-3.8-flash",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.8-flash-high",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.8-flash-medium",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.8-flash-low",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.7-flash",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.7-flash-high",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.7-flash-medium",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.7-flash-low",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.6-flash",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.6-flash-high",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.6-flash-medium",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.6-flash-low",
        Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.15),
            reasoning: Some(11.25),
            cache_creation: Some(1.875),
        },
    ),
    (
        "gemini-3.5-flash-lite",
        Pricing {
            input: Some(0.30),
            output: Some(2.50),
            cached: Some(0.03),
            reasoning: Some(3.75),
            cache_creation: Some(0.375),
        },
    ),
    (
        "gemini-3.5-flash-high",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-3-flash-preview",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-3-pro-preview",
        Pricing {
            input: Some(2.00),
            output: Some(12.00),
            cached: Some(0.25),
            reasoning: Some(18.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "gemini-3.1-pro-low",
        Pricing {
            input: Some(2.00),
            output: Some(12.00),
            cached: Some(0.25),
            reasoning: Some(18.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "gemini-3.1-pro-high",
        Pricing {
            input: Some(4.00),
            output: Some(18.00),
            cached: Some(0.50),
            reasoning: Some(27.00),
            cache_creation: Some(4.00),
        },
    ),
    (
        "gemini-pro-agent",
        Pricing {
            input: Some(4.00),
            output: Some(18.00),
            cached: Some(0.50),
            reasoning: Some(27.00),
            cache_creation: Some(4.00),
        },
    ),
    (
        "gemini-3-flash-agent",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-3.5-flash-low",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-3.5-flash-extra-low",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-3-flash",
        Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    ),
    (
        "gemini-2.5-pro",
        Pricing {
            input: Some(2.00),
            output: Some(12.00),
            cached: Some(0.25),
            reasoning: Some(18.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "gemini-2.5-flash",
        Pricing {
            input: Some(0.30),
            output: Some(2.50),
            cached: Some(0.03),
            reasoning: Some(3.75),
            cache_creation: Some(0.30),
        },
    ),
    (
        "gemini-2.5-flash-lite",
        Pricing {
            input: Some(0.15),
            output: Some(1.25),
            cached: Some(0.015),
            reasoning: Some(1.875),
            cache_creation: Some(0.15),
        },
    ),
    (
        "qwen3-coder-plus",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "qwen3-coder-flash",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "kimi-k3",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "k3",
        Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.00),
        },
    ),
    (
        "kimi-k3.1-pro",
        Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.20),
            reasoning: Some(10.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "kimi-k2.7-code",
        Pricing {
            input: Some(0.95),
            output: Some(4.00),
            cached: Some(0.19),
            reasoning: Some(4.00),
            cache_creation: Some(0.95),
        },
    ),
    (
        "kimi-k2.7-code-highspeed",
        Pricing {
            input: Some(1.90),
            output: Some(8.00),
            cached: Some(0.38),
            reasoning: Some(8.00),
            cache_creation: Some(1.90),
        },
    ),
    (
        "kimi-for-coding",
        Pricing {
            input: Some(0.95),
            output: Some(4.00),
            cached: Some(0.19),
            reasoning: Some(4.00),
            cache_creation: Some(0.95),
        },
    ),
    (
        "kimi-for-coding-highspeed",
        Pricing {
            input: Some(1.90),
            output: Some(8.00),
            cached: Some(0.38),
            reasoning: Some(8.00),
            cache_creation: Some(1.90),
        },
    ),
    (
        "kimi-k2",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "kimi-k2-thinking",
        Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    ),
    (
        "kimi-k2.5",
        Pricing {
            input: Some(1.20),
            output: Some(4.80),
            cached: Some(0.60),
            reasoning: Some(7.20),
            cache_creation: Some(1.20),
        },
    ),
    (
        "kimi-k2.5-thinking",
        Pricing {
            input: Some(1.80),
            output: Some(7.20),
            cached: Some(0.90),
            reasoning: Some(10.80),
            cache_creation: Some(1.80),
        },
    ),
    (
        "kimi-k2.6",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "kimi-latest",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "deepseek-chat",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-reasoner",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-r1",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-v3.2-chat",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-v3.2-reasoner",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-v4-flash",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-v4.1-flash",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-flash",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    ),
    (
        "deepseek-v4-pro",
        Pricing {
            input: Some(0.435),
            output: Some(0.87),
            cached: Some(0.003625),
            reasoning: Some(0.87),
            cache_creation: Some(0.435),
        },
    ),
    (
        "glm-4.6",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "glm-4.6v",
        Pricing {
            input: Some(0.75),
            output: Some(3.00),
            cached: Some(0.375),
            reasoning: Some(4.50),
            cache_creation: Some(0.75),
        },
    ),
    (
        "glm-4.7",
        Pricing {
            input: Some(0.75),
            output: Some(3.00),
            cached: Some(0.375),
            reasoning: Some(4.50),
            cache_creation: Some(0.75),
        },
    ),
    (
        "glm-5",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "MiniMax-M3",
        Pricing {
            input: Some(0.30),
            output: Some(1.20),
            cached: Some(0.06),
            reasoning: Some(1.80),
            cache_creation: Some(0.30),
        },
    ),
    (
        "MiniMax-M2.1",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "MiniMax-M2.5",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "MiniMax-M2.7",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "minimax-m2.1",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "minimax-m2.5",
        Pricing {
            input: Some(0.60),
            output: Some(2.40),
            cached: Some(0.30),
            reasoning: Some(3.60),
            cache_creation: Some(0.60),
        },
    ),
    (
        "grok-code-fast-1",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "muse-spark-1.3",
        Pricing {
            input: Some(1.25),
            output: Some(4.25),
            cached: Some(0.15),
            reasoning: Some(4.25),
            cache_creation: Some(0.0),
        },
    ),
    (
        "muse-spark-1.2",
        Pricing {
            input: Some(1.25),
            output: Some(4.25),
            cached: Some(0.15),
            reasoning: Some(4.25),
            cache_creation: Some(0.0),
        },
    ),
    (
        "muse-spark-1.1",
        Pricing {
            input: Some(1.25),
            output: Some(4.25),
            cached: Some(0.15),
            reasoning: Some(4.25),
            cache_creation: Some(0.0),
        },
    ),
    (
        "muse-spark-1.3-contributor",
        Pricing {
            input: Some(0.10),
            output: Some(0.20),
            cached: Some(0.002),
            reasoning: Some(0.20),
            cache_creation: Some(0.0),
        },
    ),
    (
        "muse-spark-1.2-contributor",
        Pricing {
            input: Some(0.10),
            output: Some(0.20),
            cached: Some(0.002),
            reasoning: Some(0.20),
            cache_creation: Some(0.0),
        },
    ),
    (
        "auto",
        Pricing {
            input: Some(2.00),
            output: Some(8.00),
            cached: Some(1.00),
            reasoning: Some(12.00),
            cache_creation: Some(2.00),
        },
    ),
    (
        "oswe-vscode-prime",
        Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    ),
    (
        "gpt-oss-120b-medium",
        Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    ),
    (
        "vision-model",
        Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    ),
    (
        "coder-model",
        Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    ),
];

/// `PROVIDER_PRICING["gh"]` asal (1 entri).
pub static PROVIDER_PRICING_GH: &[(&str, Pricing)] = &[(
    "gpt-5.3-codex",
    Pricing {
        input: Some(1.75),
        output: Some(14.00),
        cached: Some(0.175),
        reasoning: Some(14.00),
        cache_creation: Some(1.75),
    },
)];

/// `PROVIDER_PRICING["tokenrouter"]` asal (111 entri).
pub static PROVIDER_PRICING_TOKENROUTER: &[(&str, Pricing)] = &[
    (
        "MiniMax-M3",
        Pricing {
            input: Some(0.3),
            output: Some(1.2),
            cached: Some(0.06),
            reasoning: Some(1.2),
            cache_creation: None,
        },
    ),
    (
        "anthropic/claude-fable-5",
        Pricing {
            input: Some(10.0),
            output: Some(50.0),
            cached: Some(1.0),
            reasoning: Some(50.0),
            cache_creation: Some(12.5),
        },
    ),
    (
        "anthropic/claude-haiku-4.5",
        Pricing {
            input: Some(1.0),
            output: Some(5.0),
            cached: Some(0.1),
            reasoning: Some(5.0),
            cache_creation: Some(1.25),
        },
    ),
    (
        "anthropic/claude-opus-4.5",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "anthropic/claude-opus-4.6",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "anthropic/claude-opus-4.7",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "anthropic/claude-opus-4.7-fast",
        Pricing {
            input: Some(30.0),
            output: Some(150.0),
            cached: Some(3.0),
            reasoning: Some(150.0),
            cache_creation: None,
        },
    ),
    (
        "anthropic/claude-opus-4.8",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "anthropic/claude-opus-4.8-fast",
        Pricing {
            input: Some(10.0),
            output: Some(50.0),
            cached: Some(1.0),
            reasoning: Some(50.0),
            cache_creation: Some(12.5),
        },
    ),
    (
        "anthropic/claude-opus-5",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "anthropic/claude-opus-5-fast",
        Pricing {
            input: Some(10.0),
            output: Some(50.0),
            cached: Some(1.0),
            reasoning: Some(50.0),
            cache_creation: Some(12.5),
        },
    ),
    (
        "anthropic/claude-sonnet-4",
        Pricing {
            input: Some(3.0),
            output: Some(15.0),
            cached: Some(0.3),
            reasoning: Some(15.0),
            cache_creation: Some(3.75),
        },
    ),
    (
        "anthropic/claude-sonnet-4.5",
        Pricing {
            input: Some(3.0),
            output: Some(15.0),
            cached: Some(0.3),
            reasoning: Some(15.0),
            cache_creation: Some(3.75),
        },
    ),
    (
        "anthropic/claude-sonnet-4.6",
        Pricing {
            input: Some(3.0),
            output: Some(15.0),
            cached: Some(0.3),
            reasoning: Some(15.0),
            cache_creation: Some(3.75),
        },
    ),
    (
        "anthropic/claude-sonnet-5",
        Pricing {
            input: Some(2.0),
            output: Some(10.0),
            cached: Some(0.2),
            reasoning: Some(10.0),
            cache_creation: None,
        },
    ),
    (
        "claude-opus-4-8-m-aws",
        Pricing {
            input: Some(5.0),
            output: Some(25.0),
            cached: Some(0.5),
            reasoning: Some(25.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "deepseek/deepseek-v3.2",
        Pricing {
            input: Some(0.26),
            output: Some(0.38),
            cached: Some(0.13),
            reasoning: Some(0.38),
            cache_creation: None,
        },
    ),
    (
        "deepseek/deepseek-v4-flash",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: None,
        },
    ),
    (
        "deepseek/deepseek-v4-flash-0731",
        Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: None,
        },
    ),
    (
        "deepseek/deepseek-v4-pro",
        Pricing {
            input: Some(0.435),
            output: Some(0.87),
            cached: Some(0.003625),
            reasoning: Some(0.87),
            cache_creation: None,
        },
    ),
    (
        "ex/gpt-5.4",
        Pricing {
            input: Some(2.5),
            output: Some(15.0),
            cached: Some(0.25),
            reasoning: Some(15.0),
            cache_creation: None,
        },
    ),
    (
        "google/gemini-2.5-flash-image",
        Pricing {
            input: Some(0.3),
            output: Some(2.5),
            cached: None,
            reasoning: Some(2.5),
            cache_creation: None,
        },
    ),
    (
        "google/gemini-3-flash-preview",
        Pricing {
            input: Some(0.5),
            output: Some(3.0),
            cached: Some(0.05),
            reasoning: Some(3.0),
            cache_creation: Some(0.08333),
        },
    ),
    (
        "google/gemini-3-pro-image-preview",
        Pricing {
            input: Some(2.0),
            output: Some(12.0),
            cached: None,
            reasoning: Some(12.0),
            cache_creation: None,
        },
    ),
    (
        "google/gemini-3.1-flash-image-preview",
        Pricing {
            input: Some(0.5),
            output: Some(3.0),
            cached: None,
            reasoning: Some(3.0),
            cache_creation: None,
        },
    ),
    (
        "google/gemini-3.1-flash-lite-image",
        Pricing {
            input: Some(0.25),
            output: Some(1.5),
            cached: None,
            reasoning: Some(1.5),
            cache_creation: None,
        },
    ),
    (
        "google/gemini-3.1-pro-preview",
        Pricing {
            input: Some(2.0),
            output: Some(12.0),
            cached: Some(0.2),
            reasoning: Some(12.0),
            cache_creation: Some(0.375),
        },
    ),
    (
        "google/gemini-3.5-flash",
        Pricing {
            input: Some(1.5),
            output: Some(9.0),
            cached: Some(0.15),
            reasoning: Some(9.0),
            cache_creation: Some(0.08333),
        },
    ),
    (
        "google/gemini-3.5-flash-lite",
        Pricing {
            input: Some(0.3),
            output: Some(2.5),
            cached: Some(0.03),
            reasoning: Some(2.5),
            cache_creation: Some(0.08333),
        },
    ),
    (
        "google/gemini-3.6-flash",
        Pricing {
            input: Some(1.5),
            output: Some(7.5),
            cached: Some(0.15),
            reasoning: Some(7.5),
            cache_creation: Some(0.08333),
        },
    ),
    (
        "google/gemini-embedding-2",
        Pricing {
            input: Some(1.0),
            output: Some(6.0),
            cached: Some(0.1),
            reasoning: Some(6.0),
            cache_creation: None,
        },
    ),
    (
        "google/gemma-4-26b-a4b-it",
        Pricing {
            input: Some(0.06),
            output: Some(0.33),
            cached: None,
            reasoning: Some(0.33),
            cache_creation: None,
        },
    ),
    (
        "kling-3.0-turbo",
        Pricing {
            input: Some(2.1),
            output: Some(2.1),
            cached: None,
            reasoning: Some(2.1),
            cache_creation: None,
        },
    ),
    (
        "microsoft/mai-image-2.5",
        Pricing {
            input: Some(5.0),
            output: Some(47.0),
            cached: None,
            reasoning: Some(47.0),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2-her",
        Pricing {
            input: Some(0.3),
            output: Some(1.2),
            cached: Some(0.03),
            reasoning: Some(1.2),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2.1",
        Pricing {
            input: Some(0.3),
            output: Some(1.2),
            cached: Some(0.03),
            reasoning: Some(1.2),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2.1-highspeed",
        Pricing {
            input: Some(0.6),
            output: Some(2.4),
            cached: Some(0.06),
            reasoning: Some(2.4),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2.5",
        Pricing {
            input: Some(0.3),
            output: Some(1.2),
            cached: Some(0.03),
            reasoning: Some(1.2),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2.7",
        Pricing {
            input: Some(0.3),
            output: Some(1.2),
            cached: Some(0.06),
            reasoning: Some(1.2),
            cache_creation: None,
        },
    ),
    (
        "minimax/minimax-m2.7-highspeed",
        Pricing {
            input: Some(0.6),
            output: Some(2.4),
            cached: Some(0.06),
            reasoning: Some(2.4),
            cache_creation: None,
        },
    ),
    (
        "miromind/mirothinker-1-7-deepresearch",
        Pricing {
            input: Some(4.0),
            output: Some(25.0),
            cached: None,
            reasoning: Some(25.0),
            cache_creation: None,
        },
    ),
    (
        "miromind/mirothinker-1-7-deepresearch-mini",
        Pricing {
            input: Some(1.25),
            output: Some(10.0),
            cached: None,
            reasoning: Some(10.0),
            cache_creation: None,
        },
    ),
    (
        "mistralai/devstral-2512",
        Pricing {
            input: Some(0.4),
            output: Some(2.0),
            cached: Some(0.04),
            reasoning: Some(2.0),
            cache_creation: None,
        },
    ),
    (
        "mistralai/mistral-medium-3-5",
        Pricing {
            input: Some(1.5),
            output: Some(7.5),
            cached: None,
            reasoning: Some(7.5),
            cache_creation: None,
        },
    ),
    (
        "mistralai/mistral-small-2603",
        Pricing {
            input: Some(0.15),
            output: Some(0.6),
            cached: Some(0.015),
            reasoning: Some(0.6),
            cache_creation: None,
        },
    ),
    (
        "mistralai/voxtral-small-24b-2507",
        Pricing {
            input: Some(0.1),
            output: Some(0.3),
            cached: Some(0.01),
            reasoning: Some(0.3),
            cache_creation: None,
        },
    ),
    (
        "moonshotai/kimi-k2.5",
        Pricing {
            input: Some(0.6),
            output: Some(3.0),
            cached: Some(0.1),
            reasoning: Some(3.0),
            cache_creation: None,
        },
    ),
    (
        "moonshotai/kimi-k2.6",
        Pricing {
            input: Some(0.95),
            output: Some(4.0),
            cached: Some(0.16),
            reasoning: Some(4.0),
            cache_creation: None,
        },
    ),
    (
        "moonshotai/kimi-k2.7-code",
        Pricing {
            input: Some(0.9286),
            output: Some(3.8571),
            cached: Some(0.1857),
            reasoning: Some(3.8571),
            cache_creation: None,
        },
    ),
    (
        "moonshotai/kimi-k3",
        Pricing {
            input: Some(3.0),
            output: Some(15.0),
            cached: Some(0.3),
            reasoning: Some(15.0),
            cache_creation: None,
        },
    ),
    (
        "nvidia/nemotron-3-super-120b-a12b",
        Pricing {
            input: Some(0.3),
            output: Some(0.9),
            cached: Some(0.1),
            reasoning: Some(0.9),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-4o-mini",
        Pricing {
            input: Some(0.15),
            output: Some(0.6),
            cached: Some(0.075),
            reasoning: Some(0.6),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5",
        Pricing {
            input: Some(1.25),
            output: Some(10.0),
            cached: Some(0.125),
            reasoning: Some(10.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5-image",
        Pricing {
            input: Some(10.0),
            output: Some(40.0),
            cached: Some(2.5),
            reasoning: Some(40.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5-image-mini",
        Pricing {
            input: Some(2.5),
            output: Some(8.0),
            cached: Some(0.25),
            reasoning: Some(8.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5-mini",
        Pricing {
            input: Some(0.25),
            output: Some(2.0),
            cached: Some(0.025),
            reasoning: Some(2.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.2",
        Pricing {
            input: Some(1.75),
            output: Some(14.0),
            cached: Some(0.175),
            reasoning: Some(14.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.3-codex",
        Pricing {
            input: Some(1.75),
            output: Some(14.0),
            cached: Some(0.175),
            reasoning: Some(14.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.4",
        Pricing {
            input: Some(2.5),
            output: Some(15.0),
            cached: Some(0.25),
            reasoning: Some(15.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.4-image-2",
        Pricing {
            input: Some(8.0),
            output: Some(30.0),
            cached: Some(2.0),
            reasoning: Some(30.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.4-mini",
        Pricing {
            input: Some(0.75),
            output: Some(4.5),
            cached: Some(0.075),
            reasoning: Some(4.5),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.4-nano",
        Pricing {
            input: Some(0.2),
            output: Some(1.25),
            cached: Some(0.02),
            reasoning: Some(1.25),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.4-pro",
        Pricing {
            input: Some(30.0),
            output: Some(180.0),
            cached: None,
            reasoning: Some(180.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.5",
        Pricing {
            input: Some(5.0),
            output: Some(30.0),
            cached: Some(0.5),
            reasoning: Some(30.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.5-pro",
        Pricing {
            input: Some(30.0),
            output: Some(180.0),
            cached: None,
            reasoning: Some(180.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-5.6-luna",
        Pricing {
            input: Some(0.2),
            output: Some(1.2),
            cached: Some(0.02),
            reasoning: Some(1.2),
            cache_creation: Some(0.25),
        },
    ),
    (
        "openai/gpt-5.6-sol",
        Pricing {
            input: Some(5.0),
            output: Some(30.0),
            cached: Some(0.5),
            reasoning: Some(30.0),
            cache_creation: Some(6.25),
        },
    ),
    (
        "openai/gpt-5.6-terra",
        Pricing {
            input: Some(2.0),
            output: Some(12.0),
            cached: Some(0.2),
            reasoning: Some(12.0),
            cache_creation: Some(2.5),
        },
    ),
    (
        "openai/gpt-audio",
        Pricing {
            input: Some(2.5),
            output: Some(10.0),
            cached: None,
            reasoning: Some(10.0),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-audio-mini",
        Pricing {
            input: Some(0.6),
            output: Some(2.4),
            cached: None,
            reasoning: Some(2.4),
            cache_creation: None,
        },
    ),
    (
        "openai/gpt-oss-120b",
        Pricing {
            input: Some(0.039),
            output: Some(0.18),
            cached: None,
            reasoning: Some(0.18),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3-coder-next",
        Pricing {
            input: Some(0.12),
            output: Some(0.75),
            cached: Some(0.06),
            reasoning: Some(0.75),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-122b-a10b",
        Pricing {
            input: Some(0.26),
            output: Some(2.08),
            cached: None,
            reasoning: Some(2.08),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-35b-a3b",
        Pricing {
            input: Some(0.1625),
            output: Some(1.3),
            cached: None,
            reasoning: Some(1.3),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-397b-a17b",
        Pricing {
            input: Some(0.39),
            output: Some(2.34),
            cached: None,
            reasoning: Some(2.34),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-9b",
        Pricing {
            input: Some(0.1),
            output: Some(0.15),
            cached: None,
            reasoning: Some(0.15),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-flash",
        Pricing {
            input: Some(0.1048),
            output: Some(0.4194),
            cached: None,
            reasoning: Some(0.4194),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.5-plus-02-15",
        Pricing {
            input: Some(0.26),
            output: Some(1.56),
            cached: None,
            reasoning: Some(1.56),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.6-plus",
        Pricing {
            input: Some(0.54),
            output: Some(3.21),
            cached: None,
            reasoning: Some(3.21),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.7-max",
        Pricing {
            input: Some(1.25),
            output: Some(3.75),
            cached: Some(0.25),
            reasoning: Some(3.75),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.7-plus",
        Pricing {
            input: Some(0.4),
            output: Some(1.6),
            cached: Some(0.08),
            reasoning: Some(1.6),
            cache_creation: None,
        },
    ),
    (
        "qwen/qwen3.8-max",
        Pricing {
            input: Some(2.0),
            output: Some(6.0),
            cached: Some(0.25),
            reasoning: Some(6.0),
            cache_creation: Some(2.5),
        },
    ),
    (
        "qwen3.5-omni-plus",
        Pricing {
            input: Some(1.0),
            output: Some(5.7143),
            cached: None,
            reasoning: Some(5.7143),
            cache_creation: None,
        },
    ),
    (
        "qwen3.6-flash",
        Pricing {
            input: Some(0.171),
            output: Some(1.029),
            cached: Some(0.017),
            reasoning: Some(1.029),
            cache_creation: Some(0.214),
        },
    ),
    (
        "sakana/fugu-ultra",
        Pricing {
            input: Some(5.0),
            output: Some(30.0),
            cached: Some(0.5),
            reasoning: Some(30.0),
            cache_creation: None,
        },
    ),
    (
        "seed-2-0-code-preview-260328",
        Pricing {
            input: Some(1.0),
            output: Some(6.0),
            cached: Some(0.2),
            reasoning: Some(6.0),
            cache_creation: Some(0.008333),
        },
    ),
    (
        "seed-2-0-lite-260428",
        Pricing {
            input: Some(0.5),
            output: Some(4.0),
            cached: Some(0.1),
            reasoning: Some(4.0),
            cache_creation: Some(0.008333),
        },
    ),
    (
        "seed-2-0-mini-260428",
        Pricing {
            input: Some(0.2),
            output: Some(0.8),
            cached: Some(0.04),
            reasoning: Some(0.8),
            cache_creation: Some(0.00833),
        },
    ),
    (
        "seed-2-0-pro-260328",
        Pricing {
            input: Some(1.0),
            output: Some(6.0),
            cached: Some(0.2),
            reasoning: Some(6.0),
            cache_creation: Some(0.008333),
        },
    ),
    (
        "stepfun/step-3.5-flash",
        Pricing {
            input: Some(0.1),
            output: Some(0.3),
            cached: Some(0.02),
            reasoning: Some(0.3),
            cache_creation: None,
        },
    ),
    (
        "stepfun/step-3.7-flash",
        Pricing {
            input: Some(0.2),
            output: Some(1.15),
            cached: Some(0.04),
            reasoning: Some(1.15),
            cache_creation: None,
        },
    ),
    (
        "tencent/hy3-preview",
        Pricing {
            input: Some(0.066),
            output: Some(0.26),
            cached: Some(0.029),
            reasoning: Some(0.26),
            cache_creation: None,
        },
    ),
    (
        "x-ai/grok-4.1-fast",
        Pricing {
            input: Some(0.2),
            output: Some(0.5),
            cached: Some(0.05),
            reasoning: Some(0.5),
            cache_creation: None,
        },
    ),
    (
        "x-ai/grok-4.20-beta",
        Pricing {
            input: Some(2.0),
            output: Some(6.0),
            cached: Some(0.2),
            reasoning: Some(6.0),
            cache_creation: None,
        },
    ),
    (
        "x-ai/grok-4.3",
        Pricing {
            input: Some(1.25),
            output: Some(2.5),
            cached: Some(0.2),
            reasoning: Some(2.5),
            cache_creation: None,
        },
    ),
    (
        "x-ai/grok-4.5",
        Pricing {
            input: Some(2.0),
            output: Some(6.0),
            cached: Some(0.5),
            reasoning: Some(6.0),
            cache_creation: None,
        },
    ),
    (
        "x-ai/grok-build-0.1",
        Pricing {
            input: Some(1.0),
            output: Some(2.0),
            cached: Some(0.2),
            reasoning: Some(2.0),
            cache_creation: None,
        },
    ),
    (
        "xiaomi/mimo-v2-flash",
        Pricing {
            input: Some(0.1),
            output: Some(0.3),
            cached: Some(0.01),
            reasoning: Some(0.3),
            cache_creation: None,
        },
    ),
    (
        "xiaomi/mimo-v2-omni",
        Pricing {
            input: Some(0.4),
            output: Some(2.0),
            cached: Some(0.08),
            reasoning: Some(2.0),
            cache_creation: None,
        },
    ),
    (
        "xiaomi/mimo-v2-pro",
        Pricing {
            input: Some(1.0),
            output: Some(3.0),
            cached: Some(0.2),
            reasoning: Some(3.0),
            cache_creation: None,
        },
    ),
    (
        "xiaomi/mimo-v2.5",
        Pricing {
            input: Some(0.4),
            output: Some(2.0),
            cached: Some(0.08),
            reasoning: Some(2.0),
            cache_creation: None,
        },
    ),
    (
        "xiaomi/mimo-v2.5-pro",
        Pricing {
            input: Some(1.0),
            output: Some(3.0),
            cached: Some(0.2),
            reasoning: Some(3.0),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-4.5-air",
        Pricing {
            input: Some(0.13),
            output: Some(0.85),
            cached: Some(0.025),
            reasoning: Some(0.85),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-4.6",
        Pricing {
            input: Some(0.6),
            output: Some(2.2),
            cached: Some(0.11),
            reasoning: Some(2.2),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-4.6v",
        Pricing {
            input: Some(0.3),
            output: Some(0.9),
            cached: None,
            reasoning: Some(0.9),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-4.7",
        Pricing {
            input: Some(0.6),
            output: Some(2.2),
            cached: Some(0.11),
            reasoning: Some(2.2),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-5",
        Pricing {
            input: Some(1.0),
            output: Some(3.2),
            cached: Some(0.2),
            reasoning: Some(3.2),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-5-turbo",
        Pricing {
            input: Some(1.2),
            output: Some(4.0),
            cached: Some(0.24),
            reasoning: Some(4.0),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-5.1",
        Pricing {
            input: Some(1.05),
            output: Some(3.5),
            cached: Some(0.525),
            reasoning: Some(3.5),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-5.2",
        Pricing {
            input: Some(1.4),
            output: Some(4.4),
            cached: Some(0.26),
            reasoning: Some(4.4),
            cache_creation: None,
        },
    ),
    (
        "z-ai/glm-5.3-free",
        Pricing {
            input: Some(0.0),
            output: Some(0.0),
            cached: Some(0.0),
            reasoning: Some(0.0),
            cache_creation: None,
        },
    ),
];

/// Semua provider di `PROVIDER_PRICING` asal, urutan file.
pub static PROVIDER_PRICING: &[(&str, &[(&str, Pricing)])] = &[
    ("gh", PROVIDER_PRICING_GH),
    ("tokenrouter", PROVIDER_PRICING_TOKENROUTER),
];

/// Satu entri `PATTERN_PRICING` asal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternPricing {
    pub pattern: &'static str,
    pub pricing: Pricing,
}

/// `PATTERN_PRICING` asal (53 entri, first match wins).
pub static PATTERN_PRICING: &[PatternPricing] = &[
    PatternPricing {
        pattern: "*-codex-xhigh",
        pricing: Pricing {
            input: Some(10.00),
            output: Some(40.00),
            cached: Some(5.00),
            reasoning: Some(60.00),
            cache_creation: Some(10.00),
        },
    },
    PatternPricing {
        pattern: "*-codex-high",
        pricing: Pricing {
            input: Some(8.00),
            output: Some(32.00),
            cached: Some(4.00),
            reasoning: Some(48.00),
            cache_creation: Some(8.00),
        },
    },
    PatternPricing {
        pattern: "*-codex-max",
        pricing: Pricing {
            input: Some(8.00),
            output: Some(32.00),
            cached: Some(4.00),
            reasoning: Some(48.00),
            cache_creation: Some(8.00),
        },
    },
    PatternPricing {
        pattern: "*-codex-mini-*",
        pricing: Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    },
    PatternPricing {
        pattern: "*-codex-mini",
        pricing: Pricing {
            input: Some(1.50),
            output: Some(6.00),
            cached: Some(0.75),
            reasoning: Some(9.00),
            cache_creation: Some(1.50),
        },
    },
    PatternPricing {
        pattern: "*-codex-low",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "*-codex-none",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "*-codex-spark",
        pricing: Pricing {
            input: Some(3.00),
            output: Some(12.00),
            cached: Some(0.30),
            reasoning: Some(12.00),
            cache_creation: Some(3.00),
        },
    },
    PatternPricing {
        pattern: "codex-*",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "*-codex",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "claude-opus-*",
        pricing: Pricing {
            input: Some(5.00),
            output: Some(25.00),
            cached: Some(0.50),
            reasoning: Some(25.00),
            cache_creation: Some(6.25),
        },
    },
    PatternPricing {
        pattern: "claude-sonnet-*",
        pricing: Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.75),
        },
    },
    PatternPricing {
        pattern: "claude-haiku-*",
        pricing: Pricing {
            input: Some(1.00),
            output: Some(5.00),
            cached: Some(0.10),
            reasoning: Some(5.00),
            cache_creation: Some(1.25),
        },
    },
    PatternPricing {
        pattern: "claude-*",
        pricing: Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.75),
        },
    },
    PatternPricing {
        pattern: "gemini-*-flash-lite",
        pricing: Pricing {
            input: Some(0.15),
            output: Some(1.25),
            cached: Some(0.015),
            reasoning: Some(1.875),
            cache_creation: Some(0.15),
        },
    },
    PatternPricing {
        pattern: "gemini-*-flash",
        pricing: Pricing {
            input: Some(0.30),
            output: Some(2.50),
            cached: Some(0.03),
            reasoning: Some(3.75),
            cache_creation: Some(0.30),
        },
    },
    PatternPricing {
        pattern: "gemini-*-pro",
        pricing: Pricing {
            input: Some(2.00),
            output: Some(12.00),
            cached: Some(0.25),
            reasoning: Some(18.00),
            cache_creation: Some(2.00),
        },
    },
    PatternPricing {
        pattern: "gemini-4-hydrogen*",
        pricing: Pricing {
            input: Some(1.50),
            output: Some(7.50),
            cached: Some(0.075),
            reasoning: Some(7.50),
            cache_creation: Some(1.50),
        },
    },
    PatternPricing {
        pattern: "gemini-4-*",
        pricing: Pricing {
            input: Some(2.00),
            output: Some(10.00),
            cached: Some(0.10),
            reasoning: Some(10.00),
            cache_creation: Some(0.1875),
        },
    },
    PatternPricing {
        pattern: "gemini-3-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "gemini-2.5-*",
        pricing: Pricing {
            input: Some(0.30),
            output: Some(2.50),
            cached: Some(0.03),
            reasoning: Some(3.75),
            cache_creation: Some(0.30),
        },
    },
    PatternPricing {
        pattern: "gemini-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(3.00),
            cached: Some(0.03),
            reasoning: Some(4.50),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "gpt-5.6-*",
        pricing: Pricing {
            input: Some(2.50),
            output: Some(15.00),
            cached: Some(0.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    },
    PatternPricing {
        pattern: "gpt-5.3-*",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "gpt-5.2-*",
        pricing: Pricing {
            input: Some(1.75),
            output: Some(14.00),
            cached: Some(0.175),
            reasoning: Some(14.00),
            cache_creation: Some(1.75),
        },
    },
    PatternPricing {
        pattern: "gpt-5.1-*",
        pricing: Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    },
    PatternPricing {
        pattern: "gpt-5-*",
        pricing: Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    },
    PatternPricing {
        pattern: "gpt-5*",
        pricing: Pricing {
            input: Some(1.25),
            output: Some(10.00),
            cached: Some(0.625),
            reasoning: Some(10.00),
            cache_creation: Some(1.25),
        },
    },
    PatternPricing {
        pattern: "gpt-4o-*",
        pricing: Pricing {
            input: Some(0.15),
            output: Some(0.60),
            cached: Some(0.075),
            reasoning: Some(0.90),
            cache_creation: Some(0.15),
        },
    },
    PatternPricing {
        pattern: "gpt-4o",
        pricing: Pricing {
            input: Some(2.50),
            output: Some(10.00),
            cached: Some(1.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    },
    PatternPricing {
        pattern: "gpt-4*",
        pricing: Pricing {
            input: Some(2.50),
            output: Some(10.00),
            cached: Some(1.25),
            reasoning: Some(15.00),
            cache_creation: Some(2.50),
        },
    },
    PatternPricing {
        pattern: "o1-*",
        pricing: Pricing {
            input: Some(3.00),
            output: Some(12.00),
            cached: Some(1.50),
            reasoning: Some(18.00),
            cache_creation: Some(3.00),
        },
    },
    PatternPricing {
        pattern: "o1",
        pricing: Pricing {
            input: Some(15.00),
            output: Some(60.00),
            cached: Some(7.50),
            reasoning: Some(90.00),
            cache_creation: Some(15.00),
        },
    },
    PatternPricing {
        pattern: "o3-*",
        pricing: Pricing {
            input: Some(10.00),
            output: Some(40.00),
            cached: Some(5.00),
            reasoning: Some(60.00),
            cache_creation: Some(10.00),
        },
    },
    PatternPricing {
        pattern: "o4-*",
        pricing: Pricing {
            input: Some(2.00),
            output: Some(8.00),
            cached: Some(1.00),
            reasoning: Some(12.00),
            cache_creation: Some(2.00),
        },
    },
    PatternPricing {
        pattern: "qwen3-coder-*",
        pricing: Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    },
    PatternPricing {
        pattern: "qwen*-coder-*",
        pricing: Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    },
    PatternPricing {
        pattern: "qwen*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "kimi-*-thinking",
        pricing: Pricing {
            input: Some(1.80),
            output: Some(7.20),
            cached: Some(0.90),
            reasoning: Some(10.80),
            cache_creation: Some(1.80),
        },
    },
    PatternPricing {
        pattern: "kimi-k3*",
        pricing: Pricing {
            input: Some(3.00),
            output: Some(15.00),
            cached: Some(0.30),
            reasoning: Some(15.00),
            cache_creation: Some(3.00),
        },
    },
    PatternPricing {
        pattern: "kimi-k2*",
        pricing: Pricing {
            input: Some(1.20),
            output: Some(4.80),
            cached: Some(0.60),
            reasoning: Some(7.20),
            cache_creation: Some(1.20),
        },
    },
    PatternPricing {
        pattern: "kimi-*",
        pricing: Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    },
    PatternPricing {
        pattern: "deepseek-*reasoner*",
        pricing: Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    },
    PatternPricing {
        pattern: "deepseek-r*",
        pricing: Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    },
    PatternPricing {
        pattern: "deepseek-v*",
        pricing: Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    },
    PatternPricing {
        pattern: "deepseek-*",
        pricing: Pricing {
            input: Some(0.14),
            output: Some(0.28),
            cached: Some(0.0028),
            reasoning: Some(0.28),
            cache_creation: Some(0.14),
        },
    },
    PatternPricing {
        pattern: "glm-5*",
        pricing: Pricing {
            input: Some(1.00),
            output: Some(4.00),
            cached: Some(0.50),
            reasoning: Some(6.00),
            cache_creation: Some(1.00),
        },
    },
    PatternPricing {
        pattern: "glm-4*",
        pricing: Pricing {
            input: Some(0.75),
            output: Some(3.00),
            cached: Some(0.375),
            reasoning: Some(4.50),
            cache_creation: Some(0.75),
        },
    },
    PatternPricing {
        pattern: "glm-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "MiniMax-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "minimax-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "grok-code-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
    PatternPricing {
        pattern: "grok-*",
        pricing: Pricing {
            input: Some(0.50),
            output: Some(2.00),
            cached: Some(0.25),
            reasoning: Some(3.00),
            cache_creation: Some(0.50),
        },
    },
];

/// Match a model ID against a glob pattern (`*` = wildcard). Case-insensitive,
/// anchored — cermin persis `matchPattern` JS: regex `^` + segmen antar-`*`
/// yang di-escape (karakter regex lain literal) digabung `.*` + `$`, flag `i`.
pub fn match_pattern(pattern: &str, model: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let m: Vec<char> = model.to_lowercase().chars().collect();
    wildcard_match(&p, &m)
}

/// Glob matcher ekspedisi-greedy untuk satu-satunya wildcard `*`:
/// karakter lain selalu literal (JS meng-escape semua metakarakter regex).
fn wildcard_match(p: &[char], m: &[char]) -> bool {
    let (mut pi, mut mi) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while mi < m.len() {
        if pi < p.len() && p[pi] == m[mi] {
            pi += 1;
            mi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = mi;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            mi = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// `getPricingForModel(provider, model)` asal. None = JS `null`.
pub fn get_pricing_for_model(provider: Option<&str>, model: Option<&str>) -> Option<Pricing> {
    let model = model.filter(|m| !m.is_empty())?;
    // 1. Provider override
    if let Some(provider) = provider.filter(|p| !p.is_empty()) {
        if let Some((_, models)) = PROVIDER_PRICING.iter().find(|(name, _)| *name == provider) {
            if let Some((_, pricing)) = models.iter().find(|(m, _)| *m == model) {
                return Some(*pricing);
            }
        }
    }
    // 2. Free namespace
    if is_free_model(model) {
        return Some(ZERO_PRICING);
    }
    // 3. Canonical (strip vendor prefix)
    let base_model = model.rsplit('/').next().unwrap_or(model);
    if let Some((_, p)) = MODEL_PRICING.iter().find(|(m, _)| *m == base_model) {
        return Some(*p);
    }
    if let Some((_, p)) = MODEL_PRICING.iter().find(|(m, _)| *m == model) {
        return Some(*p);
    }
    // 4. Pattern (baseModel lalu model persis JS: matchPattern(p, base) || matchPattern(p, model))
    for entry in PATTERN_PRICING {
        if match_pattern(entry.pattern, base_model) || match_pattern(entry.pattern, model) {
            return Some(entry.pricing);
        }
    }
    None
}

/// `getDefaultPricing()` asal = `PROVIDER_PRICING` (bentuk GET_DEFAULTS route).
pub fn get_default_pricing() -> &'static [(&'static str, &'static [(&'static str, Pricing)])] {
    PROVIDER_PRICING
}

/// `formatCost(cost)` asal.
pub fn format_cost(cost: Option<f64>) -> String {
    match cost {
        None => "$0.00".to_string(),
        Some(c) if c.is_nan() => "$0.00".to_string(),
        Some(c) => format!("${:.2}", c),
    }
}

/// Token usage untuk `calculateCostFromTokens` asal (field JS opsional).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TokenUsage {
    pub prompt_tokens: Option<f64>,
    pub input_tokens: Option<f64>,
    pub cached_tokens: Option<f64>,
    pub cache_read_input_tokens: Option<f64>,
    pub cache_creation_input_tokens: Option<f64>,
    pub completion_tokens: Option<f64>,
    pub output_tokens: Option<f64>,
    pub reasoning_tokens: Option<f64>,
}

/// `calculateCostFromTokens(tokens, pricing)` asal — fallback `||` JS
/// (0/None falsy) dipertahankan persis via helper di bawah.
pub fn calculate_cost_from_tokens(tokens: &TokenUsage, pricing: &Pricing) -> f64 {
    fn f(v: Option<f64>) -> f64 {
        v.filter(|x| *x != 0.0).unwrap_or(0.0)
    }
    fn fv(v: Option<f64>, fallback: Option<f64>) -> f64 {
        v.filter(|x| *x != 0.0).or(fallback).unwrap_or(0.0)
    }
    // JS: a || b — b dipakai bila a falsy (0/undefined).
    let input_tokens = if tokens.prompt_tokens.filter(|x| *x != 0.0).is_some() {
        f(tokens.prompt_tokens)
    } else {
        f(tokens.input_tokens)
    };
    let cached_tokens = if tokens.cached_tokens.filter(|x| *x != 0.0).is_some() {
        f(tokens.cached_tokens)
    } else {
        f(tokens.cache_read_input_tokens)
    };
    let cache_creation_tokens = f(tokens.cache_creation_input_tokens);
    let non_cached_input = (input_tokens - cached_tokens - cache_creation_tokens).max(0.0);
    let mut cost = non_cached_input * (pricing.input.unwrap_or(0.0) / 1_000_000.0);
    if cached_tokens > 0.0 {
        cost += cached_tokens * (fv(pricing.cached, pricing.input) / 1_000_000.0);
    }
    let output_tokens = if tokens.completion_tokens.filter(|x| *x != 0.0).is_some() {
        f(tokens.completion_tokens)
    } else {
        f(tokens.output_tokens)
    };
    cost += output_tokens * (pricing.output.unwrap_or(0.0) / 1_000_000.0);
    let reasoning_tokens = f(tokens.reasoning_tokens);
    if reasoning_tokens > 0.0 {
        cost += reasoning_tokens * (fv(pricing.reasoning, pricing.output) / 1_000_000.0);
    }
    if cache_creation_tokens > 0.0 {
        cost += cache_creation_tokens * (fv(pricing.cache_creation, pricing.input) / 1_000_000.0);
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(input: f64, output: f64, cached: f64, reasoning: f64, cache_creation: f64) -> Pricing {
        Pricing::new(input, output, cached, reasoning, cache_creation)
    }

    #[test]
    fn star_glob_and_case() {
        assert!(match_pattern("*claude*", "anthropic/claude-opus-4-8"));
        assert!(match_pattern("*GPT-5*", "gpt-5-codex"));
        assert!(match_pattern("*gpt-5*", "GPT-5"));
        assert!(match_pattern("gpt-5*", "gpt-5"));
        assert!(match_pattern("*", "anything"));
        assert!(match_pattern("gpt-5", "gpt-5"));
        assert!(!match_pattern("gpt-5", "gpt-5-codex"));
        assert!(!match_pattern("*gpt-5*", "gpt-4o"));
    }

    #[test]
    fn first_match_ordering_gpt5_never_falls_to_gpt4() {
        // Urutan PATTERN_CAPABILITIES menentukan pemenang; di sini dibuktikan
        // primitifnya: "*gpt-5*" cocok untuk gpt-5*, dan TIDAK untuk pola
        // "*gpt-4*" — jadi entri gpt-5 yang lebih awal tidak pernah jatuh
        // ke entri gpt-4 generik, dan sebaliknya.
        assert!(match_pattern("*gpt-5*", "gpt-5"));
        assert!(match_pattern("*gpt-5.5*", "gpt-5.5-pro"));
        assert!(!match_pattern("*gpt-4*", "gpt-5"));
        assert!(!match_pattern("*gpt-5*", "gpt-4"));
        assert!(match_pattern("*gpt-4*", "gpt-4-turbo"));
    }

    #[test]
    fn regex_metachars_are_literal() {
        // JS meng-escape `.`/`[`/`]`/dll — hanya `*` yang spesial.
        assert!(match_pattern("*gpt-5.5*", "gpt-5.5"));
        assert!(!match_pattern("*gpt-5.5*", "gpt-5x5"));
        assert!(match_pattern("*gpt-6-sol[1m]*", "gpt-6-sol[1m]"));
        assert!(!match_pattern("*gpt-6-sol[1m]*", "gpt-6-sol1m"));
        assert!(match_pattern("*glm-5.2*", "glm-5.2"));
        assert!(!match_pattern("*glm-5.2*", "glm-5-2"));
    }

    #[test]
    fn known_model_exact_prices() {
        assert_eq!(
            get_pricing_for_model(None, Some("claude-opus-4-6")),
            Some(p(5.0, 25.0, 0.5, 25.0, 6.25))
        );
        assert_eq!(
            get_pricing_for_model(None, Some("gpt-5")),
            Some(p(1.25, 10.0, 0.625, 10.0, 1.25))
        );
        assert_eq!(
            get_pricing_for_model(None, Some("gpt-4o-mini")),
            Some(p(0.15, 0.6, 0.075, 0.9, 0.15))
        );
        assert_eq!(
            get_pricing_for_model(None, Some("deepseek/deepseek-chat")),
            Some(p(0.14, 0.28, 0.0028, 0.28, 0.14))
        );
    }

    #[test]
    fn provider_override_and_free_namespace() {
        let gh = get_pricing_for_model(Some("gh"), Some("gpt-5.3-codex")).unwrap();
        assert_eq!(gh.input, Some(1.75));
        assert_eq!(gh.cached, Some(0.175));
        let tr = get_pricing_for_model(Some("tokenrouter"), Some("openai/gpt-5.6-luna")).unwrap();
        assert_eq!(tr.input, Some(0.2));
        assert_eq!(tr.cache_creation, Some(0.25));
        assert_eq!(
            get_pricing_for_model(None, Some("cline-free/deepseek-v4.1-flash")),
            Some(ZERO_PRICING)
        );
        assert!(is_free_model("CLINE-FREE/x"));
        assert!(!is_free_model("deepseek-chat"));
    }

    #[test]
    fn wildcard_pattern_fallback() {
        // Bukan MODEL_PRICING: "gpt-5.9-turbo" -> pola "gpt-5-*"
        assert_eq!(
            get_pricing_for_model(None, Some("gpt-5.9-turbo")),
            Some(p(1.25, 10.0, 0.625, 10.0, 1.25))
        );
        // "*-codex-high" lebih dulu dari "*-codex"/"gpt-5*"
        assert_eq!(
            get_pricing_for_model(None, Some("gpt-99-codex-high")),
            Some(p(8.0, 32.0, 4.0, 48.0, 8.0))
        );
        assert_eq!(get_pricing_for_model(None, Some("unknown-model-xyz")), None);
        assert_eq!(get_pricing_for_model(None, None), None);
        assert_eq!(get_pricing_for_model(None, Some("")), None);
    }

    #[test]
    fn defaults_and_cost_helpers() {
        assert_eq!(get_default_pricing().len(), 2);
        assert_eq!(get_default_pricing()[0].0, "gh");
        assert_eq!(PROVIDER_PRICING_GH.len(), 1);
        assert!(!PROVIDER_PRICING_TOKENROUTER.is_empty());
        assert_eq!(format_cost(None), "$0.00");
        assert_eq!(format_cost(Some(f64::NAN)), "$0.00");
        assert_eq!(format_cost(Some(1.5)), "$1.50");
        let pricing = p(2.0, 10.0, 0.5, 10.0, 2.5);
        let tokens = TokenUsage {
            prompt_tokens: Some(1_000_000.0),
            cached_tokens: Some(200_000.0),
            completion_tokens: Some(100_000.0),
            ..Default::default()
        };
        let cost = calculate_cost_from_tokens(&tokens, &pricing);
        assert!(
            (cost - (800_000.0 * 2.0 + 200_000.0 * 0.5 + 100_000.0 * 10.0) / 1_000_000.0).abs()
                < 1e-12
        );
    }

    #[test]
    fn catalog_counts() {
        assert_eq!(MODEL_PRICING.len(), 134);
        assert_eq!(PATTERN_PRICING.len(), 53);
        assert_eq!(PROVIDER_PRICING_GH.len(), 1);
        assert_eq!(PROVIDER_PRICING_TOKENROUTER.len(), 111);
    }
}
