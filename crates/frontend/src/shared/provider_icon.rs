// ponytail: port 1:1 dari src/shared/components/ProviderIcon.vue. Cache `failedIds` Vue (Set global modul) dipetakan ke `thread_local!` + `RefCell<HashSet>`; di CSR thread tunggal ini setara. Ikon disajikan dari `/providers/<id>.png` (file statis Trunk, bukan fetch API).
use leptos::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;

const ICON_ALIASES: &[(&str, &str)] = &[
    ("perplexity-agent", "perplexity"),
    ("gitlab-duo", "gitlab"),
    ("vercel-ai-gateway", "vercel"),
    ("ollama-search", "ollama"),
    ("minimax-code", "minimax"),
    ("minimax-code-global", "minimax"),
    ("opencode-zen", "opencode"),
    ("deepseek-web", "deepseek"),
    ("muse-web", "muse"),
    ("gemini-web", "gemini"),
    ("chatgpt-web", "openai"),
    ("chatgpt", "openai"),
];

thread_local! {
    static FAILED_IDS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn normalize_id(provider_id: &str) -> String {
    provider_id.trim().to_ascii_lowercase()
}

fn is_failed(id: &str) -> bool {
    FAILED_IDS.with(|failed| failed.borrow().contains(id))
}

fn resolve_provider_icon_id(provider_id: &str) -> String {
    let id = normalize_id(provider_id);
    if id.is_empty() || is_failed(&id) {
        return String::new();
    }
    let aliased = ICON_ALIASES
        .iter()
        .find(|(from, _)| *from == id)
        .map(|(_, to)| *to)
        .unwrap_or(id.as_str());
    if is_failed(aliased) {
        String::new()
    } else {
        aliased.to_string()
    }
}

fn get_provider_icon_src(provider_id: &str) -> Option<String> {
    let id = resolve_provider_icon_id(provider_id);
    if id.is_empty() {
        None
    } else {
        Some(format!("/providers/{id}.png"))
    }
}

fn mark_provider_icon_missing(provider_id: &str) {
    let id = normalize_id(provider_id);
    FAILED_IDS.with(|failed| {
        let mut failed = failed.borrow_mut();
        if !id.is_empty() {
            failed.insert(id.clone());
        }
        if let Some((_, aliased)) = ICON_ALIASES.iter().find(|(from, _)| *from == id) {
            failed.insert(aliased.to_string());
        }
    });
}

fn resolve_src(src: Option<&str>, provider_id: Option<&str>) -> Option<String> {
    if let Some(provider_id) = provider_id {
        if !provider_id.is_empty() {
            return get_provider_icon_src(provider_id);
        }
    }
    let src = src?;
    if let Some(id) = src
        .strip_prefix("/providers/")
        .and_then(|rest| rest.strip_suffix(".png"))
    {
        if !id.is_empty() && !id.contains('/') {
            return get_provider_icon_src(id);
        }
    }
    Some(src.to_string())
}

/// Port ProviderIcon.vue: ikon provider dari `/providers/<id>.png` dengan fallback teks saat gagal dimuat / tidak dikenal.
#[component]
pub fn ProviderIcon(
    /// URL ikon eksplisit. Bila `provider_id` diberikan, nilai ini diabaikan (seperti Vue).
    #[prop(optional, into)]
    src: Option<String>,
    /// ID provider (mis. `claude`, `openai`, `chatgpt`); dinormalisasi + alias diterapkan.
    #[prop(optional, into)]
    provider_id: Option<String>,
    /// Teks alt gambar.
    #[prop(optional, into)]
    alt: Option<String>,
    /// Ukuran ikon dalam piksel.
    #[prop(default = 32)]
    size: u32,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
    /// Teks fallback saat ikon tidak ada/gagal.
    #[prop(default = "?".to_string(), into)]
    fallback_text: String,
    /// Warna teks fallback (CSS `color`).
    #[prop(optional, into)]
    fallback_color: Option<String>,
) -> impl IntoView {
    let errored = RwSignal::new(false);
    let initial_src = resolve_src(src.as_deref(), provider_id.as_deref());
    let show_fallback = initial_src.is_none();
    let class_text = class.unwrap_or_default();
    let fallback_class =
        format!("inline-flex items-center justify-center font-bold rounded-lg {class_text}")
            .trim()
            .to_string();
    let fallback_style = format!(
        "width:{size}px;height:{size}px;font-size:{}px{}",
        (size * 38 / 100).max(10),
        fallback_color
            .as_deref()
            .map(|c| format!(";color:{c}"))
            .unwrap_or_default(),
    );
    let provider_id_for_error = provider_id.clone();

    view! {
        {move || {
            if show_fallback || errored.get() {
                view! {
                    <span class=fallback_class.clone() style=fallback_style.clone()>
                        {fallback_text.clone()}
                    </span>
                }
                .into_any()
            } else if let Some(src) = initial_src.clone() {
                view! {
                    <img
                        src=src
                        alt=alt.clone().unwrap_or_default()
                        width=size
                        height=size
                        class=class_text.clone()
                        loading="lazy"
                        decoding="async"
                        on:error={
                            let provider_id_for_error = provider_id_for_error.clone();
                            move |_| {
                                if let Some(provider_id) = provider_id_for_error.as_deref() {
                                    mark_provider_icon_missing(provider_id);
                                }
                                errored.set(true);
                            }
                        }
                    />
                }
                .into_any()
            } else {
                ().into_any()
            }
        }}
    }
}
