//! Dashboard halaman utama A (L6): overview, providers, provider detail/new, usage, combos.
//!
//! ponytail: komponen bersama Vue (Card/Button/Badge/Toggle/Input/Select/Modal/
//! SegmentedControl/Drawer/ProviderIcon) dirender setara secara lokal di modul ini
//! agar halaman L6 tidak bergantung pada file shared L1/L2/L5/L9 yang belum terpasang
//! di lib.rs. Ganti helper lokal ini dengan shared crate::shared saat koordinator
//! menyambungkannya; kelas Tailwind dan teks dipertahankan persis.

use leptos::prelude::*;

pub mod basic_chat;
pub mod cli_tools;
pub mod combos;
pub mod console_log;
pub mod endpoint;
pub mod media_providers;
pub mod mitm;
pub mod overview;
pub mod profile;
pub mod provider_detail;
pub mod provider_new;
pub mod providers;
pub mod proxy_pools;
pub mod pxpipe;
pub mod quota;
pub mod settings;
pub mod skills;
pub mod token_saver;
pub mod tools;
pub mod translator;
pub mod usage;

pub use basic_chat::BasicChatPage;
pub use cli_tools::{CliToolDetailPage, CliToolsPage};
pub use combos::CombosPage;
pub use console_log::ConsoleLogPage;
pub use endpoint::EndpointPage;
pub use media_providers::{MediaComboPage, MediaProviderDetailPage, MediaProvidersPage};
pub use mitm::MitmPage;
pub use overview::DashboardOverviewPage;
pub use profile::ProfilePage;
pub use provider_detail::ProviderDetailPage;
pub use provider_new::ProviderNewPage;
pub use providers::ProvidersPage;
pub use proxy_pools::ProxyPoolsPage;
pub use pxpipe::PxpipePage;
pub use quota::QuotaPage;
pub use settings::{PricingPage, SettingsPage};
pub use skills::SkillsPage;
pub use token_saver::TokenSaverPage;
pub use translator::TranslatorPage;
pub use usage::UsagePage;

// ---------------------------------------------------------------------------
// Helper lokal setara shared primitives (L1/L2). Kelas persis dari Vue.

#[component]
pub(crate) fn Icon(
    #[prop(into)] name: String,
    #[prop(into, optional)] class: Option<String>,
) -> impl IntoView {
    let cls = format!("material-symbols-outlined {}", class.unwrap_or_default())
        .trim_end()
        .to_string();
    view! { <span class=cls>{name}</span> }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BtnVariant {
    #[default]
    Primary,
    Secondary,
    Outline,
    Ghost,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BtnSize {
    #[default]
    Md,
    Sm,
}

pub(crate) fn btn_class(variant: BtnVariant, size: BtnSize, class: &str) -> String {
    let variant = match variant {
        BtnVariant::Primary => "bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted",
        BtnVariant::Secondary => "bg-white/50 hover:bg-white/65 dark:bg-white/10 dark:hover:bg-white/14 border border-border text-text-main disabled:opacity-50",
        BtnVariant::Outline => "bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05]",
        BtnVariant::Ghost => "text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main",
        BtnVariant::Danger => "bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted",
    };
    let size = match size {
        BtnSize::Md => "h-9 px-4 text-sm rounded-full",
        BtnSize::Sm => "h-7 px-3 text-xs rounded-full",
    };
    format!("lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 {variant} {size} {class}")
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn Btn(
    #[prop(default = BtnVariant::Primary)] variant: BtnVariant,
    #[prop(default = BtnSize::Md)] size: BtnSize,
    #[prop(into, optional)] icon: Option<String>,
    #[prop(into, optional)] class: Option<String>,
    // ponytail: MaybeSignal agar call site bisa `disabled=true` maupun `disabled=move || ...` tanpa mengubah semua pemanggilan.
    #[prop(default = Signal::stored(false), into)] disabled: Signal<bool>,
    #[prop(optional)] on_click: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    let cls = btn_class(variant, size, &class.unwrap_or_default());
    let icon_v = icon.map(|i| view! { <span aria-hidden="true" class="material-symbols-outlined text-[18px]">{i}</span> });
    view! {
        <button
            type="button"
            class=cls
            disabled=disabled
            on:click=move |_| {
                if let Some(cb) = on_click {
                    cb.run(());
                }
            }
        >
            {icon_v}
            {children()}
        </button>
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Pad {
    None,
    Xs,
    Sm,
    #[default]
    Md,
}

impl Pad {
    pub(crate) fn class(self) -> &'static str {
        match self {
            Pad::None => "",
            Pad::Xs => "p-3",
            Pad::Sm => "p-4",
            Pad::Md => "p-6",
        }
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn Card(
    #[prop(default = Pad::Md)] pad: Pad,
    #[prop(into, optional)] class: Option<String>,
    children: Children,
) -> impl IntoView {
    let cls = format!(
        "lg-surface rounded-[18px] {} {}",
        pad.class(),
        class.unwrap_or_default()
    );
    view! { <div class=cls>{children()}</div> }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BadgeVariant {
    #[default]
    Default,
    Neutral,
    Primary,
    Success,
    Warning,
    Error,
    Info,
}

impl BadgeVariant {
    pub(crate) fn class(self) -> &'static str {
        match self {
            BadgeVariant::Default | BadgeVariant::Neutral => "bg-surface-2 text-text-muted",
            BadgeVariant::Primary => "bg-brand-500/10 text-brand-700 dark:text-brand-300",
            BadgeVariant::Success => "bg-green-500/10 text-green-700 dark:text-green-400",
            BadgeVariant::Warning => "bg-amber-500/10 text-amber-700 dark:text-amber-400",
            BadgeVariant::Error => "bg-red-500/10 text-red-700 dark:text-red-400",
            BadgeVariant::Info => "bg-blue-500/10 text-blue-700 dark:text-blue-400",
        }
    }
    pub(crate) fn dot(self) -> &'static str {
        match self {
            BadgeVariant::Success => "bg-green-500",
            BadgeVariant::Warning => "bg-yellow-500",
            BadgeVariant::Error => "bg-red-500",
            BadgeVariant::Info => "bg-blue-500",
            BadgeVariant::Primary => "bg-brand-500",
            BadgeVariant::Default | BadgeVariant::Neutral => "bg-gray-500",
        }
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn Badge(
    #[prop(default = BadgeVariant::Default)] variant: BadgeVariant,
    #[prop(default = false)] dot: bool,
    #[prop(into, optional)] class: Option<String>,
    children: Children,
) -> impl IntoView {
    let cls = format!("inline-flex items-center gap-1.5 rounded-full font-semibold border border-black/[0.06] dark:border-white/10 {} px-2 py-0.5 text-[10px] {}", variant.class(), class.unwrap_or_default());
    let dot_v = if dot {
        Some(view! { <span class=format!("size-1.5 rounded-full {}", variant.dot()) /> })
    } else {
        None
    };
    view! { <span class=cls>{dot_v}{children()}</span> }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn ToggleBtn(
    #[prop(into)] checked: Signal<bool>,
    #[prop(default = Signal::stored(false), into)] disabled: Signal<bool>,
    #[prop(default = false)] small: bool,
    #[prop(into, optional)] title: Option<String>,
    #[prop(into, optional)] label: Option<String>,
    #[prop(into, optional)] description: Option<String>,
    #[prop(optional)] on_change: Option<Callback<bool>>,
) -> impl IntoView {
    let (track, thumb, translate) = if small {
        ("w-8 h-4", "size-3", "translate-x-4")
    } else {
        ("w-11 h-6", "size-5", "translate-x-5")
    };
    let track = track.to_string();
    let thumb = thumb.to_string();
    let translate = translate.to_string();
    let has_label = label.is_some() || description.is_some();
    let aria = label
        .clone()
        .or_else(|| title.clone())
        .unwrap_or_else(|| "Toggle".to_string());
    let label_txt = label.clone().unwrap_or_default();
    let desc_txt = description.clone().unwrap_or_default();
    let on_change2 = on_change;
    let disabled_sig = disabled;
    view! {
        <div class="flex items-center gap-3" class:opacity-50=move || disabled_sig.get() class:cursor-not-allowed=move || disabled_sig.get()>
            <button
                type="button"
                role="switch"
                aria-checked=move || checked.get()
                aria-label=aria.clone()
                title=title
                disabled=disabled_sig
                class=move || {
                    format!(
                        "relative inline-flex shrink-0 cursor-pointer rounded-full before:absolute before:-inset-2.5 transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)] focus:outline-none focus:ring-2 focus:ring-brand-500/30 {} {} {}",
                        track,
                        if checked.get() { "bg-brand-600" } else { "lg-inset" },
                        if disabled_sig.get() { "cursor-not-allowed" } else { "" }
                    )
                }
                on:click=move |_| {
                    if disabled_sig.get_untracked() {
                        return;
                    }
                    let next = !checked.get();
                    if let Some(cb) = on_change2 {
                        cb.run(next);
                    }
                }
            >
                <span
                    class=move || {
                        format!(
                            "pointer-events-none inline-block rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.20)] transform transition duration-300 [transition-timing-function:var(--lg-ease-spring)] {} {} mt-0.5",
                            thumb,
                            if checked.get() { translate.clone() } else { "translate-x-0.5".to_string() }
                        )
                    }
                />
            </button>
            {has_label.then(|| view! {
                <div class="flex flex-col">
                    {(!label_txt.is_empty()).then(|| view! { <span class="text-sm font-medium text-text-main">{label_txt.clone()}</span> })}
                    {(!desc_txt.is_empty()).then(|| view! { <span class="text-xs text-text-muted">{desc_txt.clone()}</span> })}
                </div>
            })}
        </div>
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn TextInput(
    #[prop(into)] value: Signal<String>,
    #[prop(into, optional)] placeholder: Option<String>,
    #[prop(into, optional)] label: Option<String>,
    #[prop(default = Signal::stored(String::new()), into)] error: Signal<String>,
    #[prop(into, optional)] hint: Option<String>,
    #[prop(into, optional)] class: Option<String>,
    #[prop(into, optional)] input_class: Option<String>,
    #[prop(optional, into)] input_type: Option<String>,
    #[prop(default = false)] required: bool,
    #[prop(optional)] on_input: Option<Callback<String>>,
) -> impl IntoView {
    let placeholder = placeholder.unwrap_or_default();
    let has_error = !error.get_untracked().is_empty();
    let error_txt = error.clone();
    let hint_txt = hint.clone().unwrap_or_default();
    let input_cls = format!(
        "w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 ease-out disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm {} {}",
        input_class.unwrap_or_default(),
        if has_error { "ring-1 ring-red-500 focus:ring-2 focus:ring-red-500/40 border-red-500/40" } else { "" }
    );
    let label_v = label.map(|l| {
        view! {
            <label class="text-sm font-medium text-text-main">
                {l}
                {required.then(|| view! { <span class="text-red-500 ml-1">"*"</span> })}
            </label>
        }
    });
    let err_v = has_error.then(|| {
        view! {
            <p role="alert" class="text-xs text-red-500 flex items-center gap-1">
                <span aria-hidden="true" class="material-symbols-outlined text-[14px]">"error"</span>
                {move || error_txt.get()}
            </p>
        }
    });
    let hint_v = (!has_error && !hint_txt.is_empty())
        .then(|| view! { <p class="text-xs text-text-muted">{hint_txt.clone()}</p> });
    view! {
        <div class=format!("flex flex-col gap-1.5 {}", class.unwrap_or_default())>
            {label_v}
            <input
                type=input_type.unwrap_or_else(|| "text".to_string())
                placeholder=placeholder
                required=required
                class=input_cls
                prop:value=move || value.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    if let Some(cb) = on_input {
                        cb.run(v);
                    }
                }
            />
            {err_v}
            {hint_v}
        </div>
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn SelectInput(
    #[prop(into)] value: Signal<String>,
    #[prop(into, optional)] label: Option<String>,
    #[prop(into)] options: Vec<(String, String)>,
    #[prop(into, optional)] placeholder: Option<String>,
    #[prop(into, optional)] class: Option<String>,
    #[prop(into, optional)] select_class: Option<String>,
    #[prop(default = Signal::stored(String::new()), into)] error: Signal<String>,
    #[prop(default = false)] disabled: bool,
    #[prop(optional)] on_change: Option<Callback<String>>,
) -> impl IntoView {
    let label_v =
        label.map(|l| view! { <label class="text-sm font-medium text-text-main">{l}</label> });
    let placeholder = placeholder.unwrap_or_else(|| "Select an option".to_string());
    let opts = options
        .into_iter()
        .map(|(v, l)| view! { <option value=v.clone()>{l}</option> })
        .collect_view();
    view! {
        <div class=format!("flex flex-col gap-1.5 {}", class.unwrap_or_default())>
            {label_v}
            <div class="relative">
                <select
                    disabled=disabled
                    class=format!("w-full py-2.5 px-3.5 pr-10 text-sm text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm {}", select_class.unwrap_or_default())
                    prop:value=move || value.get()
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        if let Some(cb) = on_change {
                            cb.run(v);
                        }
                    }
                >
                    <option value="" disabled>{placeholder}</option>
                    {opts}
                </select>
            </div>
            {move || (!error.get().is_empty()).then(|| view! {
                <p role="alert" class="text-xs text-red-500 flex items-center gap-1">
                    <span aria-hidden="true" class="material-symbols-outlined text-[14px]">"error"</span>
                    {move || error.get()}
                </p>
            })}
        </div>
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ModalSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl ModalSize {
    pub(crate) fn class(self) -> &'static str {
        match self {
            ModalSize::Sm => "max-w-sm",
            ModalSize::Md => "max-w-md",
            ModalSize::Lg => "max-w-lg",
            ModalSize::Xl => "max-w-xl",
        }
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn Modal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = Signal::stored("Dialog".to_string()), into)] title: Signal<String>,
    #[prop(default = ModalSize::Md)] size: ModalSize,
    #[prop(optional)] on_close: Option<Callback<()>>,
    children: ChildrenFn,
) -> impl IntoView {
    let close = on_close;
    let title_sig = title;
    view! {
        {move || {
            open.get().then(|| {
                let close = close;
                let title_sig = title_sig;
                view! {
            <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                <div
                    class="absolute inset-0 lg-scrim fade-in"
                    on:click=move |_| {
                        if let Some(cb) = close {
                            cb.run(());
                        }
                    }
                />
                <div
                    role="dialog"
                    aria-modal="true"
                    aria-label=move || { let t = title_sig.get(); if t.is_empty() { "Dialog".to_string() } else { t } }
                    tabindex="-1"
                    class=format!("relative w-full lg-glass-strong rounded-[28px] lg-materialize {}", size.class())
                >
                    <div class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
                        <h2 class="min-w-0 truncate text-lg font-semibold text-text-main">{move || title_sig.get()}</h2>
                        <button
                            type="button"
                            aria-label="Close"
                            class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/[0.04] hover:text-text-main dark:hover:bg-white/8"
                            on:click=move |_| {
                                if let Some(cb) = close {
                                    cb.run(());
                                }
                            }
                        >
                            <span class="material-symbols-outlined text-[18px]">"close"</span>
                        </button>
                    </div>
                    <div class="p-6 max-h-[calc(85vh-100px)] overflow-y-auto custom-scrollbar">
                        {children()}
                    </div>
                </div>
            </div>
                }
            })
        }}
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn ConfirmModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = Signal::stored("Confirm".to_string()), into)] title: Signal<String>,
    #[prop(default = Signal::stored(String::new()), into)] message: Signal<String>,
    #[prop(default = Signal::stored("Confirm".to_string()), into)] confirm_text: Signal<String>,
    #[prop(default = BadgeVariant::Default)] variant: BadgeVariant,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_confirm: Option<Callback<()>>,
) -> impl IntoView {
    let close = on_close;
    let close2 = on_close;
    let message_txt = message;
    view! {
        <Modal open=open title=title size=ModalSize::Sm on_close=Callback::new(move |_| { if let Some(cb) = close2 { cb.run(()); } })>
            <p class="text-text-muted">{move || message_txt.get()}</p>
            <div class="flex items-center justify-end gap-3 pt-4">
                <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Btn>
                <Btn
                    variant=match variant {
                        BadgeVariant::Error => BtnVariant::Danger,
                        _ => BtnVariant::Primary,
                    }
                    on_click=Callback::new(move |_| { if let Some(cb) = on_confirm { cb.run(()); } })
                >
                    {move || confirm_text.get()}
                </Btn>
            </div>
        </Modal>
    }
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn Segmented(
    #[prop(into)] value: Signal<String>,
    #[prop(into)] options: Vec<(String, String)>,
    #[prop(default = false)] small: bool,
    #[prop(into, optional)] class: Option<String>,
    #[prop(optional)] on_change: Option<Callback<String>>,
) -> impl IntoView {
    let size_cls = if small { "h-7 text-xs" } else { "h-9 text-sm" };
    let opts = options
        .into_iter()
        .map(|(v, l)| {
            let v2 = v.clone();
            let v3 = v.clone();
            view! {
                <button
                    type="button"
                    aria-pressed=move || value.get() == v2
                    class=move || {
                        format!(
                            "lg-btn shrink-0 px-4 rounded-full font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)] {} {}",
                            size_cls,
                            if value.get() == v3 { "lg-segment-active bg-white/90 text-text-main dark:bg-white/12" } else { "text-text-muted hover:text-text-main" }
                        )
                    }
                    on:click={
                        let v2 = v.clone();
                        move |_| {
                            if let Some(cb) = on_change {
                                cb.run(v2.clone());
                            }
                        }
                    }
                >
                    {l.clone()}
                </button>
            }
        })
        .collect_view();
    view! {
        <div role="group" class=format!("inline-flex items-center p-1 rounded-full overflow-x-auto lg-inset {}", class.unwrap_or_default())>
            {opts}
        </div>
    }
}

// ---------------------------------------------------------------------------
// ProviderIcon lokal setara shared (img + fallback teks, tanpa state error jaringan).

pub(crate) fn provider_icon_src(id: &str) -> String {
    let alias = match id {
        "perplexity-agent" => "perplexity",
        "gitlab-duo" => "gitlab",
        "vercel-ai-gateway" => "vercel",
        "ollama-search" => "ollama",
        "minimax-code" | "minimax-code-global" => "minimax",
        "opencode-zen" => "opencode",
        "deepseek-web" => "deepseek",
        "muse-web" => "muse",
        "gemini-web" => "gemini",
        "chatgpt-web" | "chatgpt" => "openai",
        other => other,
    };
    format!("/providers/{alias}.png")
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn ProviderIconImg(
    #[prop(into)] src: String,
    #[prop(into, optional)] alt: Option<String>,
    #[prop(default = 30)] size: i32,
    #[prop(into, optional)] class: Option<String>,
    #[prop(into, optional)] fallback_text: Option<String>,
    #[prop(into, optional)] fallback_color: Option<String>,
) -> impl IntoView {
    let (failed, set_failed) = signal(false);
    let fb = fallback_text.clone().unwrap_or_else(|| "?".to_string());
    let fcolor = fallback_color.unwrap_or_default();
    let alt = alt.unwrap_or_default();
    let cls = class.clone().unwrap_or_default();
    let fb2 = fb.clone();
    let cls2 = cls.clone();
    let cls_img = cls.clone();
    let src_img = src;
    let alt_img = alt;
    view! {
        {move || {
            if failed.get() {
                let fb_span = fb2.clone();
                let cls_span = cls2.clone();
                let fcolor_span = fcolor.clone();
                view! {
                    <span
                        class=format!("inline-flex items-center justify-center font-bold rounded-lg {cls_span}")
                        style=format!("width:{size}px;height:{size}px;color:{fcolor_span};font-size:{}px", (size as f64 * 0.38).floor() as i32)
                    >
                        {fb_span}
                    </span>
                }.into_any()
            } else {
                let src_i = src_img.clone();
                let alt_i = alt_img.clone();
                let cls_i = cls_img.clone();
                view! {
                    <img
                        src=src_i
                        alt=alt_i
                        width=size
                        height=size
                        loading="lazy"
                        decoding="async"
                        class=cls_i
                        on:error=move |_| set_failed.set(true)
                    />
                }.into_any()
            }
        }}
    }
}

pub(crate) fn fmt_int(n: i64) -> String {
    let s = n.abs().to_string();
    let neg = n < 0;
    let mut out = String::new();
    let mut group = 0;
    for ch in s.chars().rev() {
        if group == 3 {
            out.push(',');
            group = 0;
        }
        out.push(ch);
        group += 1;
    }
    let rev: String = out.chars().rev().collect();
    if neg {
        format!("-{rev}")
    } else {
        rev
    }
}

pub(crate) fn fmt_cost(n: f64) -> String {
    format!("${n:.2}")
}

pub(crate) fn fmt_compact(n: i64) -> String {
    let a = n.abs();
    if a >= 1_000_000_000 {
        let v = a as f64 / 1e9;
        return format!("{v:.1}B");
    }
    if a >= 1_000_000 {
        let v = a as f64 / 1e6;
        return if v.fract() == 0.0 {
            format!("{}M", v as i64)
        } else {
            format!("{v:.1}M")
        };
    }
    if a >= 1_000 {
        return format!("{}K", a / 1000);
    }
    n.to_string()
}

pub(crate) fn caps_badges(vision: bool, reasoning: bool) -> impl IntoView {
    let v = vision.then(|| {
        view! {
            <span title="Vision — Supports image input" class="inline-flex items-center">
                <span class="material-symbols-outlined leading-none cursor-help text-blue-500" style="font-size: 16px">"visibility"</span>
            </span>
        }
    });
    let r = reasoning.then(|| {
        view! {
            <span title="Reasoning — Supports reasoning / thinking" class="inline-flex items-center">
                <span class="material-symbols-outlined leading-none cursor-help text-amber-500" style="font-size: 16px">"neurology"</span>
            </span>
        }
    });
    view! {
        <span class="inline-flex items-center gap-0.5">
            {v}
            {r}
        </span>
    }
}

// ---------------------------------------------------------------------------
// Katalog provider preview statis (port dari preview* Vue providers/page.vue +
// providers/[id]/page.vue). Data lokal; ponytail: ganti dengan respons API saat
// endpoint area ini terport.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ProviderCategory {
    OAuth,
    Free,
    FreeTier,
    Apikey,
    WebCookie,
}

pub(crate) struct ProviderEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub color: &'static str,
    pub text_icon: &'static str,
    pub alias: &'static str,
    pub category: ProviderCategory,
    pub oauth: bool,
    pub apikey: bool,
    pub no_auth: bool,
    pub models: &'static [(&'static str, &'static str)],
}

pub(crate) fn provider_by_id(id: &str) -> Option<&'static ProviderEntry> {
    PREVIEW_PROVIDERS.iter().find(|p| p.id == id)
}

pub(crate) fn provider_icon_path(p: &ProviderEntry) -> String {
    if let Some(rest) = p.id.strip_prefix("openai-compatible-") {
        let _ = rest;
        return "/providers/oai-cc.png".to_string();
    }
    if p.id.starts_with("anthropic-compatible-") {
        return "/providers/anthropic-m.png".to_string();
    }
    provider_icon_src(p.id)
}

pub(crate) fn icon_bg(color: &str) -> String {
    if color.len() > 7 {
        color.to_string()
    } else {
        format!("{color}15")
    }
}
pub(crate) const PREVIEW_PROVIDERS: &[ProviderEntry] = &[
    ProviderEntry {
        id: "antigravity",
        name: "Antigravity",
        color: "#F59E0B",
        text_icon: "AN",
        alias: "ag",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gemini-4-hydrogen-xhigh", "Gemini 4 Hydrogen (XHigh)"),
            ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)"),
            ("gemini-4-hydrogen-medium", "Gemini 4 Hydrogen (Medium)"),
            ("gemini-4-hydrogen-low", "Gemini 4 Hydrogen (Low)"),
            ("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            ("gemini-4-carbon-high", "Gemini 4 Carbon (High)"),
            ("gemini-4-carbon-medium", "Gemini 4 Carbon (Medium)"),
            ("gemini-4-carbon-low", "Gemini 4 Carbon (Low)"),
            ("gemini-4-carbon", "Gemini 4 Carbon"),
            ("gemini-4-argon-high", "Gemini 4 Argon (High)"),
            ("gemini-4-argon-medium", "Gemini 4 Argon (Medium)"),
            ("gemini-4-argon-low", "Gemini 4 Argon (Low)"),
            ("gemini-4-argon", "Gemini 4 Argon"),
            ("gemini-4-neon-xhigh", "Gemini 4 Neon (XHigh)"),
            ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
        ],
    },
    ProviderEntry {
        id: "chatgpt",
        name: "ChatGPT (plan)",
        color: "#10A37F",
        text_icon: "GPT",
        alias: "cgt",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gpt-6.3-astra", "GPT 6.3 Astra"),
            ("gpt-6.2-sol", "GPT 6.2 Sol"),
            ("gpt-6.2-astra", "GPT 6.2 Astra"),
            ("gpt-6.1-sol", "GPT 6.1 Sol"),
            ("gpt-6.1-terra", "GPT 6.1 Terra"),
            ("gpt-6-sol", "GPT 6.0 Sol"),
            ("gpt-6-astra", "GPT 6.0 Astra"),
            ("gpt-6-luna", "GPT 6.0 Luna"),
            ("gpt-5.6-sol", "GPT 5.6 Sol"),
            ("gpt-5.6-terra", "GPT 5.6 Terra"),
            ("gpt-5.6-luna", "GPT 5.6 Luna"),
        ],
    },
    ProviderEntry {
        id: "claude",
        name: "Claude Code",
        color: "#D97757",
        text_icon: "CL",
        alias: "cc",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("claude-fable-5-2", "Claude Fable 5.2"),
            ("claude-opus-5-5", "Claude Opus 5.5"),
            ("claude-opus-5", "Claude Opus 5"),
            ("claude-fable-5", "Claude Fable 5"),
            ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            ("claude-sonnet-5", "Claude Sonnet 5"),
            ("claude-haiku-5-5", "Claude Haiku 5.5"),
            ("claude-haiku-4-5-20251001", "Claude 4.5 Haiku"),
        ],
    },
    ProviderEntry {
        id: "cline",
        name: "Cline",
        color: "#5B9BD5",
        text_icon: "CL",
        alias: "cl",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("anthropic/claude-opus-4.7", "Claude Opus 4.7"),
            ("anthropic/claude-sonnet-4.6", "Claude Sonnet 4.6"),
            ("anthropic/claude-opus-4.6", "Claude Opus 4.6"),
            ("openai/gpt-5.3-codex", "GPT-5.3 Codex"),
            ("openai/gpt-5.4", "GPT-5.4"),
            ("google/gemini-3.1-pro-preview", "Gemini 3.1 Pro Preview"),
            (
                "google/gemini-3.1-flash-lite-preview",
                "Gemini 3.1 Flash Lite Preview",
            ),
            ("kwaipilot/kat-coder-pro", "KAT Coder Pro"),
        ],
    },
    ProviderEntry {
        id: "clinepass",
        name: "ClinePass",
        color: "#5B9BD5",
        text_icon: "CP",
        alias: "clinepass",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("cline-pass/glm-5.2", "GLM-5.2 (ClinePass)"),
            ("cline-pass/kimi-k2.7-code", "Kimi K2.7 Code (ClinePass)"),
            ("cline-pass/kimi-k2.6", "Kimi K2.6 (ClinePass)"),
            ("cline-pass/deepseek-v4-pro", "DeepSeek V4 Pro (ClinePass)"),
            (
                "cline-pass/deepseek-v4-flash",
                "DeepSeek V4 Flash (ClinePass)",
            ),
            ("cline-pass/mimo-v2.5", "MiMo-V2.5 (ClinePass)"),
            ("cline-pass/mimo-v2.5-pro", "MiMo-V2.5-Pro (ClinePass)"),
            ("cline-pass/minimax-m3", "MiniMax M3 (ClinePass)"),
            ("cline-pass/qwen3.7-max", "Qwen3.7 Max (ClinePass)"),
            ("cline-pass/qwen3.7-plus", "Qwen3.7 Plus (ClinePass)"),
        ],
    },
    ProviderEntry {
        id: "codebuddy-cn",
        name: "CodeBuddy CN",
        color: "#006EFF",
        text_icon: "CO",
        alias: "cbcn",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("glm-5.2", "GLM-5.2"),
            ("glm-5.1", "GLM-5.1"),
            ("minimax-m3", "MiniMax-M3"),
            ("hy3", "Hy3"),
            ("hy4-preview", "Hy4-Preview"),
            ("glm-5.3", "GLM-5.3"),
            ("glm-5.3-flash", "GLM-5.3-Flash"),
            ("kimi-k3-1", "Kimi-K3"),
            ("kimi-k2.8-preview", "Kimi-K2.8-Preview"),
            ("deepseek-v4-pro", "DeepSeek-V4-Pro"),
            ("deepseek-v4.1-flash", "DeepSeek-V4.1-Flash"),
        ],
    },
    ProviderEntry {
        id: "codebuddy-intl",
        name: "CodeBuddy",
        color: "#006EFF",
        text_icon: "CO",
        alias: "cbai",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("glm-5.2", "GLM-5.2"),
            ("glm-5.1", "GLM-5.1"),
            ("glm-5.0", "GLM-5.0"),
            ("glm-5.0-turbo", "GLM-5.0-Turbo"),
            ("glm-5v-turbo", "GLM-5v-Turbo"),
            ("glm-4.7", "GLM-4.7"),
            ("minimax-m3", "MiniMax-M3"),
            ("minimax-m2.7", "MiniMax-M2.7"),
            ("kimi-k2.7", "Kimi-K2.7-Code"),
            ("kimi-k2.6", "Kimi-K2.6"),
            ("kimi-k2.5", "Kimi-K2.5"),
            ("hy3-preview", "Hy3 Preview"),
            ("deepseek-v4-pro", "DeepSeek-V4-Pro"),
            ("deepseek-v4.1-flash", "DeepSeek-V4.1-Flash"),
            ("deepseek-v3-2-volc", "DeepSeek-V3.2"),
        ],
    },
    ProviderEntry {
        id: "codex",
        name: "OpenAI Codex",
        color: "#3B82F6",
        text_icon: "CO",
        alias: "cx",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gpt-6.3-astra", "GPT 6.3 Astra"),
            ("gpt-6.3-astra[1m]", "GPT 6.3 Astra (extended context)"),
            ("gpt-6.2-sol", "GPT 6.2 Sol"),
            ("gpt-6.2-sol[1m]", "GPT 6.2 Sol (extended context)"),
            ("gpt-6.2-astra", "GPT 6.2 Astra"),
            ("gpt-6.2-astra[1m]", "GPT 6.2 Astra (extended context)"),
            ("gpt-6.1-sol", "GPT 6.1 Sol"),
            ("gpt-6.1-terra", "GPT 6.1 Terra"),
            ("gpt-6-astra", "GPT 6.0 Astra"),
            ("gpt-6-astra[1m]", "GPT 6.0 Astra (extended context)"),
            ("gpt-6-sol", "GPT 6.0 Sol"),
            ("gpt-6-sol[1m]", "GPT 6.0 Sol (extended context)"),
            ("gpt-6-luna", "GPT 6.0 Luna"),
            ("gpt-6-luna[1m]", "GPT 6.0 Luna (extended context)"),
            ("gpt-5.6-sol", "GPT 5.6 Sol"),
        ],
    },
    ProviderEntry {
        id: "cursor",
        name: "Cursor IDE",
        color: "#00D4AA",
        text_icon: "CU",
        alias: "cu",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("default", "Auto (Server Picks)"),
            ("grok-4.7", "Grok 4.7"),
            ("grok-4.6", "Grok 4.6"),
            ("grok-4.5", "Grok 4.5"),
            ("grok-4", "Grok 4"),
            ("grok-3", "Grok 3"),
            ("grok-composer-2.5", "Grok Composer 2.5"),
            ("grok-composer-2", "Grok Composer 2"),
            (
                "claude-4.5-opus-high-thinking",
                "Claude 4.5 Opus High Thinking",
            ),
            ("claude-4.5-opus-high", "Claude 4.5 Opus High"),
            ("claude-4.5-sonnet-thinking", "Claude 4.5 Sonnet Thinking"),
            ("claude-4.5-sonnet", "Claude 4.5 Sonnet"),
            ("claude-4.5-haiku", "Claude 4.5 Haiku"),
            ("claude-4.5-opus", "Claude 4.5 Opus"),
            ("gpt-5.2-codex", "GPT 5.2 Codex"),
        ],
    },
    ProviderEntry {
        id: "github",
        name: "GitHub Copilot",
        color: "#333333",
        text_icon: "GI",
        alias: "gh",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gpt-5-mini", "GPT-5 Mini"),
            ("gpt-5.3-codex", "GPT-5.3 Codex"),
            ("gpt-5.4", "GPT-5.4"),
            ("gpt-5.4-mini", "GPT-5.4 Mini"),
            ("gpt-5.5", "GPT-5.5"),
            ("gpt-5.6-luna", "GPT-5.6 Luna"),
            ("gpt-5.6-sol", "GPT-5.6 Sol"),
            ("gpt-5.6-terra", "GPT-5.6 Terra"),
            ("gpt-6-astra", "GPT-6 Astra"),
            ("gpt-6-luna", "GPT-6 Luna"),
            ("gpt-6-sol", "GPT-6 Sol"),
            ("gpt-6.1-sol", "GPT-6.1 Sol"),
            ("claude-fable-5", "Claude Fable 5"),
            ("claude-haiku-4.5", "Claude Haiku 4.5"),
            ("claude-haiku-5.5", "Claude Haiku 5.5"),
        ],
    },
    ProviderEntry {
        id: "glm",
        name: "Zai GLM Coding",
        color: "#2563EB",
        text_icon: "GL",
        alias: "glm",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("glm-5.4", "GLM 5.4"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.3-flash", "GLM 5.3 Flash (Vision)"),
            ("glm-5.2", "GLM 5.2"),
            ("glm-5.1", "GLM 5.1"),
            ("glm-5-turbo", "GLM 5 Turbo"),
            ("glm-5", "GLM 5"),
            ("glm-4.7", "GLM 4.7"),
            ("glm-4.6v", "GLM 4.6V (Vision)"),
        ],
    },
    ProviderEntry {
        id: "google-ai-plan",
        name: "Google AI Ultra",
        color: "#4285F4",
        text_icon: "GO",
        alias: "gaip",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("gemini-4-carbon", "Gemini 4 Carbon"),
            ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite"),
            ("gemini-flash-lite-latest", "Gemini Flash-Lite Latest"),
        ],
    },
    ProviderEntry {
        id: "grok-cli",
        name: "Grok CLI (Grok Build)",
        color: "#1DA1F2",
        text_icon: "GC",
        alias: "gcli",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("grok-4.7", "Grok 4.7"),
            ("grok-4.5", "Grok 4.5"),
            ("grok-4.5-high", "Grok 4.5 (High)"),
            ("grok-4.5-medium", "Grok 4.5 (Medium)"),
            ("grok-4.5-low", "Grok 4.5 (Low)"),
        ],
    },
    ProviderEntry {
        id: "kilocode",
        name: "Kilo Code",
        color: "#FF6B35",
        text_icon: "KC",
        alias: "kc",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("anthropic/claude-sonnet-4-20250514", "Claude Sonnet 4"),
            ("anthropic/claude-opus-4-20250514", "Claude Opus 4"),
            ("google/gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("google/gemini-2.5-flash", "Gemini 2.5 Flash"),
            ("openai/gpt-4.1", "GPT-4.1"),
            ("openai/o3", "o3"),
            ("deepseek/deepseek-chat", "DeepSeek Chat"),
            ("deepseek/deepseek-reasoner", "DeepSeek Reasoner"),
        ],
    },
    ProviderEntry {
        id: "kimi",
        name: "Kimi",
        color: "#1E3A8A",
        text_icon: "KM",
        alias: "kimi",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("kimi-k3", "Kimi K3"),
            ("k3", "Kimi K3 (Code)"),
            ("k3.1-pro", "Kimi K3.1 Pro (Code)"),
            ("k3.1-pro-highspeed", "Kimi K3.1 Pro Highspeed (Code)"),
            ("kimi-for-coding", "Kimi for Coding"),
            ("kimi-for-coding-highspeed", "Kimi for Coding Highspeed"),
            ("kimi-k2.7-code", "Kimi K2.7 Code"),
            ("kimi-k2.7-code-highspeed", "Kimi K2.7 Code Highspeed"),
            ("kimi-k2.6", "Kimi K2.6"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("kimi-k2.5-thinking", "Kimi K2.5 Thinking"),
            ("kimi-latest", "Kimi Latest"),
        ],
    },
    ProviderEntry {
        id: "minimax-code-global",
        name: "MiniMax Code (Global)",
        color: "#FF4D4F",
        text_icon: "MM",
        alias: "mmg",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("MiniMax-M3.1-Flash-Preview", "MiniMax M3.1 Flash Preview"),
            ("MiniMax-M3", "MiniMax M3"),
            ("MiniMax-M2.7", "MiniMax M2.7"),
            ("MiniMax-M2.7-highspeed", "MiniMax M2.7 Highspeed"),
        ],
    },
    ProviderEntry {
        id: "minimax-code",
        name: "MiniMax Code",
        color: "#FF4D4F",
        text_icon: "MM",
        alias: "mm",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("MiniMax-M3.1-Flash-Preview", "MiniMax M3.1 Flash Preview"),
            ("MiniMax-M3", "MiniMax M3"),
            ("MiniMax-M2.7", "MiniMax M2.7"),
            ("MiniMax-M2.7-highspeed", "MiniMax M2.7 Highspeed"),
        ],
    },
    ProviderEntry {
        id: "muse",
        name: "Muse (Meta Model API)",
        color: "#0866FF",
        text_icon: "MU",
        alias: "muse",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("muse-spark-1.3", "Muse Spark 1.3"),
            ("muse-spark-1.2", "Muse Spark 1.2"),
            ("muse-spark-1.1", "Muse Spark 1.1"),
            ("muse-spark-1.3-contributor", "Muse Spark 1.3 Contributor"),
            ("muse-spark-1.2-contributor", "Muse Spark 1.2 Contributor"),
        ],
    },
    ProviderEntry {
        id: "qoder-cn",
        name: "Qoder CN",
        color: "#EC4899",
        text_icon: "QO",
        alias: "qdcn",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("ultimate", "Ultimate"),
            ("auto", "Auto"),
            ("performance", "Performance"),
            ("efficient", "Efficient"),
            ("lite", "Lite"),
            ("qmodel_38max", "Qwen3.8-Max"),
            ("qmodel_latest", "Qwen3.7-Max"),
            ("qmodel", "Qwen3.7-Plus"),
            ("qfmodel", "Qwen3.8-Flash"),
            ("kmodel_latest", "Kimi-K3"),
            ("kmodel", "Kimi-K2.7-Code"),
            ("gmodel", "GLM-5.3"),
            ("gfmodel", "GLM-5.3-Flash"),
            ("dmodel", "DeepSeek-V4-Pro"),
            ("dfmodel", "DeepSeek-V4-Flash"),
        ],
    },
    ProviderEntry {
        id: "qoder",
        name: "Qoder",
        color: "#EC4899",
        text_icon: "QO",
        alias: "qd",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("ultimate", "Ultimate"),
            ("auto", "Auto"),
            ("performance", "Performance"),
            ("efficient", "Efficient"),
            ("lite", "Lite"),
            ("qmodel_38max", "Qwen3.8-Max"),
            ("qmodel_latest", "Qwen3.7-Max"),
            ("qmodel", "Qwen3.7-Plus"),
            ("qfmodel", "Qwen3.8-Flash"),
            ("kmodel_latest", "Kimi-K3"),
            ("kmodel", "Kimi-K2.7-Code"),
            ("gmodel", "GLM-5.3"),
            ("gfmodel", "GLM-5.3-Flash"),
            ("dmodel", "DeepSeek-V4-Pro"),
            ("dfmodel", "DeepSeek-V4-Flash"),
        ],
    },
    ProviderEntry {
        id: "trae",
        name: "Trae",
        color: "#FF6A00",
        text_icon: "TR",
        alias: "tr",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("auto", "Auto (Server Picks)"),
            ("work", "Work (Fast)"),
            ("gemini-3.1-pro", "Gemini 3.1 Pro"),
            ("gemini-3-flash-solo", "Gemini 3 Flash"),
            ("minimax-m3", "MiniMax M3"),
            ("minimax-m2.7", "MiniMax M2.7"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("gpt-5.4", "GPT 5.4"),
            ("gpt-5.2", "GPT 5.2"),
        ],
    },
    ProviderEntry {
        id: "windsurf",
        name: "Windsurf",
        color: "#14B8A6",
        text_icon: "WI",
        alias: "ws",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("swe-1.6-fast", "SWE-1.6 Fast"),
            ("swe-1.6", "SWE-1.6"),
            ("swe-1.5-fast", "SWE-1.5 Fast"),
            ("swe-1.5", "SWE-1.5"),
            ("claude-opus-4.7-max", "Claude Opus 4.7 Max"),
            ("claude-opus-4.7-xhigh", "Claude Opus 4.7 XHigh"),
            ("claude-opus-4.7-high", "Claude Opus 4.7 High"),
            ("claude-opus-4.7-medium", "Claude Opus 4.7 Medium"),
            ("claude-opus-4.7-low", "Claude Opus 4.7 Low"),
            ("claude-opus-4.7-review", "Claude Opus 4.7 Review"),
            (
                "claude-sonnet-4.6-thinking-1m",
                "Claude Sonnet 4.6 Thinking 1M",
            ),
            ("claude-sonnet-4.6-1m", "Claude Sonnet 4.6 1M"),
            ("claude-sonnet-4.6-thinking", "Claude Sonnet 4.6 Thinking"),
            ("claude-sonnet-4.6", "Claude Sonnet 4.6"),
            ("claude-opus-4.6-thinking", "Claude Opus 4.6 Thinking"),
        ],
    },
    ProviderEntry {
        id: "grok-tts",
        name: "xAI (Grok)",
        color: "#1DA1F2",
        text_icon: "XA",
        alias: "xai",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("grok-4.7", "Grok 4.7"),
            ("grok-4.6", "Grok 4.6"),
            ("grok-4.5", "Grok 4.5"),
            ("grok-4", "Grok 4"),
            ("grok-4-fast-reasoning", "Grok 4 Fast Reasoning"),
            ("grok-code-fast-1", "Grok Code Fast"),
            ("grok-3", "Grok 3"),
        ],
    },
    ProviderEntry {
        id: "xiaomi-mimo",
        name: "Xiaomi MiMo",
        color: "#FF6900",
        text_icon: "XM",
        alias: "xiaomi-mimo",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("mimo-v2.6-pro", "MiMo V2.6 Pro"),
            ("mimo-v2.6-flash", "MiMo V2.6 Flash"),
            ("mimo-v2.6-pro-ultraspeed", "MiMo V2.6 Pro UltraSpeed"),
            ("mimo-v2.5-pro", "MiMo V2.5 Pro"),
            ("mimo-v2.5", "MiMo V2.5"),
            ("mimo-v2-omni", "MiMo V2 Omni"),
            ("mimo-v2-flash", "MiMo V2 Flash"),
        ],
    },
    ProviderEntry {
        id: "zed",
        name: "Zed",
        color: "#A855F7",
        text_icon: "ZE",
        alias: "zd",
        category: ProviderCategory::OAuth,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "gemini-cli",
        name: "Gemini CLI",
        color: "#4285F4",
        text_icon: "GE",
        alias: "gc",
        category: ProviderCategory::Free,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("gemini-3.1-pro-preview", "Gemini 3.1 Pro Preview"),
            ("gemini-3-pro-preview", "Gemini 3 Pro Preview"),
            ("gemini-3-flash-preview", "Gemini 3 Flash Preview"),
            (
                "gemini-3.1-flash-lite-preview",
                "Gemini 3.1 Flash Lite Preview",
            ),
            ("gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("gemini-2.5-flash", "Gemini 2.5 Flash"),
            ("gemini-2.5-flash-lite", "Gemini 2.5 Flash Lite"),
        ],
    },
    ProviderEntry {
        id: "kiro",
        name: "Kiro AI",
        color: "#FF6B35",
        text_icon: "KI",
        alias: "kr",
        category: ProviderCategory::Free,
        oauth: true,
        apikey: false,
        no_auth: false,
        models: &[
            ("claude-opus-5.5", "Claude Opus 5.5"),
            ("claude-opus-5.5-thinking", "Claude Opus 5.5 (Thinking)"),
            ("claude-opus-5.5-agentic", "Claude Opus 5.5 (Agentic)"),
            (
                "claude-opus-5.5-thinking-agentic",
                "Claude Opus 5.5 (Thinking + Agentic)",
            ),
            ("claude-opus-5", "Claude Opus 5"),
            ("claude-opus-5-thinking", "Claude Opus 5 (Thinking)"),
            ("claude-opus-5-agentic", "Claude Opus 5 (Agentic)"),
            (
                "claude-opus-5-thinking-agentic",
                "Claude Opus 5 (Thinking + Agentic)",
            ),
            ("claude-opus-4.8", "Claude Opus 4.8"),
            ("claude-opus-4.8-thinking", "Claude Opus 4.8 (Thinking)"),
            ("claude-opus-4.8-agentic", "Claude Opus 4.8 (Agentic)"),
            (
                "claude-opus-4.8-thinking-agentic",
                "Claude Opus 4.8 (Thinking + Agentic)",
            ),
            ("claude-opus-4.7", "Claude Opus 4.7"),
            ("claude-opus-4.7-thinking", "Claude Opus 4.7 (Thinking)"),
            ("claude-opus-4.7-agentic", "Claude Opus 4.7 (Agentic)"),
        ],
    },
    ProviderEntry {
        id: "opencode",
        name: "OpenCode Free",
        color: "#E87040",
        text_icon: "OC",
        alias: "oc",
        category: ProviderCategory::Free,
        oauth: true,
        apikey: false,
        no_auth: true,
        models: &[
            (
                "muse-spark-1.2-contributor-free",
                "Muse Spark 1.2 Contributor Free",
            ),
            (
                "muse-spark-1.3-contributor-free",
                "Muse Spark 1.3 Contributor Free",
            ),
            ("union-alpha", "Union Alpha Free"),
        ],
    },
    ProviderEntry {
        id: "agnes",
        name: "Agnes AI",
        color: "#7C3AED",
        text_icon: "AG",
        alias: "agnes",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("agnes-2.5-flash", "Agnes 2.5 Flash"),
            ("agnes-2.5-pro", "Agnes 2.5 Pro"),
            ("agnes-2.5-pro-beta", "Agnes 2.5 Pro Beta"),
            ("agnes-3.0-flash", "Agnes 3.0 Flash"),
        ],
    },
    ProviderEntry {
        id: "api-airforce",
        name: "API.airforce",
        color: "#0EA5E9",
        text_icon: "AF",
        alias: "af",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gpt-oss-120b", "GPT-OSS 120B (Free)"),
            ("gpt-oss-20b", "GPT-OSS 20B (Free)"),
            ("kimi-k2.7-code", "Kimi K2.7 Code (Free)"),
        ],
    },
    ProviderEntry {
        id: "bazaarlink",
        name: "Bazaarlink",
        color: "#DC2626",
        text_icon: "BZ",
        alias: "bzl",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("auto:free", "Auto Free (Zero Cost)"),
            ("claude-opus-4.7", "Claude Opus 4.7"),
            ("claude-sonnet-4.6", "Claude Sonnet 4.6"),
            ("claude-haiku-4.5", "Claude Haiku 4.5"),
            ("gpt-5.5", "GPT-5.5"),
            ("gpt-5.4", "GPT-5.4"),
            ("gpt-5.4-mini", "GPT-5.4 Mini"),
            ("gpt-5.4-nano", "GPT-5.4 Nano"),
            ("grok-4.3", "Grok 4.3"),
            ("grok-4.20", "Grok 4.20"),
            ("gemini-3.1-pro-preview", "Gemini 3.1 Pro"),
            ("gemini-3-flash-preview", "Gemini 3 Flash"),
            ("gemini-3.1-flash-lite-preview", "Gemini 3.1 Flash Lite"),
            ("kimi-k2.6", "Kimi K2.6"),
            ("kimi-k2.5", "Kimi K2.5"),
        ],
    },
    ProviderEntry {
        id: "byteplus",
        name: "BytePlus ModelArk",
        color: "#2563EB",
        text_icon: "BP",
        alias: "byteplus",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("seed-2-0-pro-260328", "Seed 2.0 Pro"),
            ("seed-2-0-code-preview-260328", "Seed 2.0 Code Preview"),
            ("seed-2-0-mini-260215", "Seed 2.0 Mini"),
            ("seed-2-0-lite-260228", "Seed 2.0 Lite"),
            ("kimi-k2-thinking-251104", "Kimi K2 Thinking"),
            ("glm-4-7-251222", "GLM 4.7"),
            ("gpt-oss-120b-250805", "GPT-OSS-120B"),
        ],
    },
    ProviderEntry {
        id: "cloudflare-ai",
        name: "Cloudflare",
        color: "#F38020",
        text_icon: "CF",
        alias: "cloudflare-ai",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            (
                "@cf/meta/llama-3.1-8b-instruct-awq",
                "Llama 3.1 8B Instruct AWQ",
            ),
            (
                "@cf/mistralai/mistral-small-3.1-24b-instruct",
                "Mistral Small 3.1 24B Instruct",
            ),
            (
                "@cf/meta/llama-3.3-70b-instruct-fp8-fast",
                "Llama 3.3 70B Instruct FP8 Fast",
            ),
            (
                "@cf/meta/llama-4-scout-17b-16e-instruct",
                "Llama 4 Scout 17B Instruct",
            ),
            (
                "@cf/deepseek-ai/deepseek-v4.1-flash-1017",
                "DeepSeek V4.1 Flash",
            ),
            ("@cf/google/gemma-4-26b-a4b-it", "Gemma 4 26B A4B IT"),
            ("@cf/moonshotai/kimi-k2.5", "Kimi K2.5"),
            ("@cf/zai-org/glm-4.7-flash", "GLM 4.7 Flash"),
            ("@cf/zai-org/glm-5.3", "GLM 5.3"),
            ("@cf/openai/gpt-oss-120b", "GPT OSS 120B"),
            ("@cf/openai/gpt-oss-20b", "GPT OSS 20B"),
            (
                "@cf/qwen/qwen2.5-coder-32b-instruct",
                "Qwen 2.5 Coder 32B Instruct",
            ),
            ("@cf/qwen/qwen3.8-27b", "Qwen 3.8 27B"),
        ],
    },
    ProviderEntry {
        id: "gemini",
        name: "Gemini",
        color: "#4285F4",
        text_icon: "GE",
        alias: "gemini",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            ("gemini-4-argon", "Gemini 4 Argon"),
            ("gemini-3.8-flash", "Gemini 3.8 Flash"),
            ("gemini-3.7-flash", "Gemini 3.7 Flash"),
            ("gemini-3.6-flash", "Gemini 3.6 Flash"),
            ("gemini-3.5-flash-lite", "Gemini 3.5 Flash Lite"),
            ("gemini-3.1-pro-preview", "Gemini 3.1 Pro Preview"),
            (
                "gemini-3.1-flash-lite-preview",
                "Gemini 3.1 Flash Lite Preview",
            ),
            ("gemini-3-flash-preview", "Gemini 3 Flash Preview"),
            ("gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("gemini-2.5-flash", "Gemini 2.5 Flash"),
            ("gemini-2.5-flash-lite", "Gemini 2.5 Flash Lite"),
            ("gemma-4-31b-it", "Gemma 4 31B IT"),
        ],
    },
    ProviderEntry {
        id: "kilo-gateway",
        name: "Kilo Gateway",
        color: "#8B5CF6",
        text_icon: "KG",
        alias: "kgw",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("kilo-auto/free", "Kilo Auto Free"),
            (
                "nvidia/nemotron-3-super-120b-a12b:free",
                "Nemotron 3 Super 120B (Free)",
            ),
            (
                "nvidia/nemotron-3-ultra-550b-a55b:free",
                "Nemotron 3 Ultra 550B (Free)",
            ),
            (
                "kwaipilot/kat-coder-pro-v2.5:free",
                "Kat Coder Pro v2.5 (Free)",
            ),
            ("kilo-auto/frontier", "Kilo Auto Frontier"),
            ("kilo-auto/balanced", "Kilo Auto Balanced"),
        ],
    },
    ProviderEntry {
        id: "kimchi",
        name: "Kimchi",
        color: "#FF521D",
        text_icon: "KC",
        alias: "kimchi",
        category: ProviderCategory::FreeTier,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("minimax-m3", "MiniMax-M3"),
            ("kimi-k2.7", "Kimi-K2.7"),
            ("kimi-k2.6", "Kimi-K2.6"),
            ("kimi-k2.5", "Kimi-K2.5"),
            ("nemotron-3-ultra-fp4", "Nemotron 3 Ultra FP4"),
            ("minimax-m2.7", "MiniMax-M2.7"),
            ("claude-opus-4-6", "Claude Opus 4.6"),
            ("claude-sonnet-4-6", "Claude Sonnet 4.6"),
        ],
    },
    ProviderEntry {
        id: "nous",
        name: "Nous Research",
        color: "#7C3AED",
        text_icon: "NR",
        alias: "nous",
        category: ProviderCategory::FreeTier,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("meituan/longcat-2.0:free", "Meituan: LongCat 2.0"),
            (
                "meituan/longcat-2.5-preview:free",
                "Meituan: LongCat 2.5 Preview",
            ),
            ("stepfun/step-5-preview:free", "StepFun: Step 5 Preview"),
            ("upstage/solar-mini4:free", "Upstage: Solar Mini 4"),
            ("stepfun/step-3.7-flash:free", "StepFun: Step 3.7 Flash"),
            ("poolside/laguna-s-2.1:free", "Poolside: Laguna S 2.1"),
            ("poolside/laguna-xs-2.1:free", "Poolside: Laguna XS 2.1"),
            ("stealth/missingno", "MissingNo"),
        ],
    },
    ProviderEntry {
        id: "nvidia",
        name: "NVIDIA NIM",
        color: "#76B900",
        text_icon: "NV",
        alias: "nvidia",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            (
                "nvidia/nemotron-3.5-lightning-30b-a3b",
                "Nemotron 3.5 Lightning",
            ),
            ("nvidia/nemotron-3.5-bolt-e4b", "Nemotron 3.5 Bolt"),
            (
                "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning",
                "Nemotron 3 Nano Omni",
            ),
            ("nvidia/nemotron-3-ultra-550b-a55b", "Nemotron 3 Ultra"),
            ("poolside/laguna-xs-2.1", "Laguna XS 2.1"),
            ("meta/llama-guard-4-12b", "Llama Guard 4 12B"),
            (
                "nvidia/riva-translate-4b-instruct-v2",
                "Riva Translate 4B v2",
            ),
            ("meta/llama-3.3-70b-instruct", "Llama 3.3 70B Instruct"),
            ("minimaxai/minimax-m2.7", "MiniMax M2.7"),
            ("minimaxai/minimax-m3", "MiniMax M3"),
            ("minimaxai/minimax-m3.1-flash", "MiniMax M3.1 Flash"),
            ("z-ai/glm-5.2", "GLM 5.2"),
            ("deepseek-ai/deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-ai/deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("moonshotai/kimi-k2.6", "Kimi K2.6"),
        ],
    },
    ProviderEntry {
        id: "ollama",
        name: "Ollama Cloud",
        color: "#ffffffff",
        text_icon: "OL",
        alias: "ollama",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gpt-oss:120b", "GPT OSS 120B"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("glm-5", "GLM 5"),
            ("minimax-m2.5", "MiniMax M2.5"),
            ("glm-4.7-flash", "GLM 4.7 Flash"),
            ("qwen3.5", "Qwen3.5"),
            ("minimax-m3", "MiniMax M3"),
            ("deepseek-v4.1-flash:cloud", "DeepSeek V4.1 Flash"),
        ],
    },
    ProviderEntry {
        id: "openrouter",
        name: "OpenRouter",
        color: "#F97316",
        text_icon: "OR",
        alias: "openrouter",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "poolside",
        name: "Poolside",
        color: "#0EA5E9",
        text_icon: "PS",
        alias: "poolside",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("poolside/laguna-s-2.1", "Laguna S 2.1"),
            ("poolside/laguna-xs-2.1", "Laguna XS 2.1"),
        ],
    },
    ProviderEntry {
        id: "vertex",
        name: "Vertex AI",
        color: "#4285F4",
        text_icon: "VX",
        alias: "vertex",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gemini-4-argon", "Gemini 4 Argon"),
            ("gemini-3.1-pro-preview", "Gemini 3.1 Pro Preview"),
            (
                "gemini-3.1-flash-lite-preview",
                "Gemini 3.1 Flash Lite Preview",
            ),
            ("gemini-3-flash-preview", "Gemini 3 Flash Preview"),
            ("gemini-2.5-flash", "Gemini 2.5 Flash"),
        ],
    },
    ProviderEntry {
        id: "alicode-intl",
        name: "Alibaba Coding",
        color: "#FF6A00",
        text_icon: "ALi",
        alias: "alicode-intl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("qwen3.5-plus", "Qwen3.5 Plus"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("glm-5", "GLM 5"),
            ("MiniMax-M2.5", "MiniMax M2.5"),
            ("qwen3-coder-next", "Qwen3 Coder Next"),
            ("qwen3-coder-plus", "Qwen3 Coder Plus"),
            ("glm-4.7", "GLM 4.7"),
        ],
    },
    ProviderEntry {
        id: "alicode",
        name: "Alibaba",
        color: "#FF6A00",
        text_icon: "ALi",
        alias: "alicode",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("qwen3.5-plus", "Qwen3.5 Plus"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("glm-5", "GLM 5"),
            ("MiniMax-M2.5", "MiniMax M2.5"),
            ("qwen3-max-2026-01-23", "Qwen3 Max"),
            ("qwen3-coder-next", "Qwen3 Coder Next"),
            ("qwen3-coder-plus", "Qwen3 Coder Plus"),
            ("glm-4.7", "GLM 4.7"),
        ],
    },
    ProviderEntry {
        id: "alims-intl",
        name: "Alibaba Studio",
        color: "#FF6A00",
        text_icon: "ALi",
        alias: "alims-intl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("qwen3.5-plus", "Qwen3.5 Plus"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("glm-5", "GLM 5"),
            ("MiniMax-M2.5", "MiniMax M2.5"),
            ("qwen3-coder-next", "Qwen3 Coder Next"),
            ("qwen3-coder-plus", "Qwen3 Coder Plus"),
            ("glm-4.7", "GLM 4.7"),
        ],
    },
    ProviderEntry {
        id: "alitp-intl",
        name: "Alibaba Token Plan",
        color: "#FF6A00",
        text_icon: "ATP",
        alias: "alitp-intl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("auto", "Auto"),
            ("qwen4-max", "Qwen4 Max"),
            ("qwen4-max-preview", "Qwen4 Max Preview"),
            ("qwen3.8-max", "Qwen3.8 Max"),
            ("qwen3.8-max-preview", "Qwen3.8 Max Preview"),
            ("qwen3.8-flash", "Qwen3.8 Flash"),
            ("qwen3.7-max", "Qwen3.7 Max"),
            ("qwen3.7-plus", "Qwen3.7 Plus"),
            ("qwen3.6-flash", "Qwen3.6 Flash"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.2", "GLM 5.2"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-pro-0813", "DeepSeek V4 Pro 0813"),
            ("deepseek-v4-flash-0731", "DeepSeek V4 Flash 0731"),
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
        ],
    },
    ProviderEntry {
        id: "anthropic",
        name: "Anthropic",
        color: "#D97757",
        text_icon: "AN",
        alias: "anthropic",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("claude-sonnet-4-20250514", "Claude Sonnet 4"),
            ("claude-opus-4-20250514", "Claude Opus 4"),
            ("claude-3-5-sonnet-20241022", "Claude 3.5 Sonnet"),
        ],
    },
    ProviderEntry {
        id: "atria",
        name: "Atria Dawn",
        color: "#C2410C",
        text_icon: "AD",
        alias: "atria",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[("Atria-Dawn-Preview", "Atria Dawn Preview")],
    },
    ProviderEntry {
        id: "azure",
        name: "Azure OpenAI",
        color: "#0078D4",
        text_icon: "AZ",
        alias: "azure",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "bai",
        name: "B.AI",
        color: "#0369A1",
        text_icon: "BA",
        alias: "bai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "baidu",
        name: "Baidu Qianfan",
        color: "#2932E1",
        text_icon: "BD",
        alias: "qianfan",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("glm-5.2", "GLM 5.2"),
            ("glm-5.1", "GLM 5.1"),
            ("kimi-k2.6", "Kimi K2.6"),
            ("qwen3.5-397b-a17b", "Qwen 3.5 397B A17B"),
            ("qwen3.5-27b", "Qwen 3.5 27B"),
        ],
    },
    ProviderEntry {
        id: "bedrock-xai",
        name: "AWS Bedrock (xAI)",
        color: "#FF9900",
        text_icon: "BX",
        alias: "brx",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("us.xai.grok-4.6", "Grok 4.6"),
            ("global.xai.grok-4.6", "Grok 4.6 (global)"),
        ],
    },
    ProviderEntry {
        id: "bedrock",
        name: "AWS Bedrock",
        color: "#FF9900",
        text_icon: "BR",
        alias: "br",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("us.anthropic.claude-opus-5", "Claude Opus 5"),
            ("us.anthropic.claude-sonnet-5", "Claude Sonnet 5"),
            ("us.anthropic.claude-fable-5", "Claude Fable 5"),
            ("us.anthropic.claude-opus-4-8", "Claude Opus 4.8"),
            ("us.anthropic.claude-opus-4-7", "Claude Opus 4.7"),
            ("us.anthropic.claude-sonnet-4-6", "Claude Sonnet 4.6"),
            (
                "us.anthropic.claude-opus-4-5-20251101-v1:0",
                "Claude Opus 4.5",
            ),
            (
                "us.anthropic.claude-sonnet-4-5-20250929-v1:0",
                "Claude Sonnet 4.5",
            ),
            (
                "us.anthropic.claude-opus-4-1-20250805-v1:0",
                "Claude Opus 4.1",
            ),
            (
                "us.anthropic.claude-sonnet-4-20250514-v1:0",
                "Claude Sonnet 4",
            ),
            (
                "us.anthropic.claude-3-haiku-20240307-v1:0",
                "Claude 3 Haiku",
            ),
        ],
    },
    ProviderEntry {
        id: "blackbox",
        name: "Blackbox AI",
        color: "#5B5FEF",
        text_icon: "BB",
        alias: "blackbox",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("claude-fable-5", "Claude Fable 5"),
            ("claude-opus-4.8", "Claude Opus 4.8"),
            ("claude-sonnet-4.6", "Claude Sonnet 4.6"),
            ("gpt-5.5", "GPT-5.5"),
            ("gpt-5.4-pro", "GPT-5.4 Pro"),
            ("gpt-5.4", "GPT-5.4"),
            ("gpt-5.3-codex", "GPT-5.3 Codex"),
            ("gpt-5.4-nano", "GPT-5.4 Nano"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("grok-4.3", "Grok 4.3"),
        ],
    },
    ProviderEntry {
        id: "cerebras",
        name: "Cerebras",
        color: "#FF4F00",
        text_icon: "CB",
        alias: "cerebras",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gpt-oss-120b", "GPT OSS 120B"),
            ("zai-glm-4.7", "ZAI GLM 4.7"),
            ("llama-3.3-70b", "Llama 3.3 70B"),
            ("llama-4-scout-17b-16e-instruct", "Llama 4 Scout"),
            ("qwen-3-235b-a22b-instruct-2507", "Qwen3 235B A22B"),
            ("qwen-3-32b", "Qwen3 32B"),
        ],
    },
    ProviderEntry {
        id: "chutes",
        name: "Chutes AI",
        color: "#ffffffff",
        text_icon: "CH",
        alias: "chutes",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "cohere",
        name: "Cohere",
        color: "#39594D",
        text_icon: "CO",
        alias: "cohere",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("command-r-plus-08-2024", "Command R+ (Aug 2024)"),
            ("command-r-08-2024", "Command R (Aug 2024)"),
            ("command-a-03-2025", "Command A (Mar 2025)"),
        ],
    },
    ProviderEntry {
        id: "commandcode",
        name: "Command Code",
        color: "#000000",
        text_icon: "CC",
        alias: "commandcode",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek/deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek/deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("moonshotai/Kimi-K3.1-Pro", "Kimi K3.1 Pro"),
            ("moonshotai/Kimi-K2.7-Code", "Kimi K2.7 Code"),
            (
                "moonshotai/Kimi-K2.7-Code-Highspeed",
                "Kimi K2.7 Code HighSpeed",
            ),
            ("moonshotai/Kimi-K2.6", "Kimi K2.6"),
            ("moonshotai/Kimi-K2.5", "Kimi K2.5"),
            ("zai-org/GLM-5.4", "GLM 5.4"),
            ("zai-org/GLM-5.2", "GLM 5.2"),
            ("zai-org/GLM-5.2-Fast", "GLM 5.2 Fast"),
            ("zai-org/GLM-5.1", "GLM 5.1"),
            ("zai-org/GLM-5", "GLM 5"),
            ("MiniMaxAI/MiniMax-M3", "MiniMax M3"),
            ("MiniMaxAI/MiniMax-M2.7", "MiniMax M2.7"),
            ("MiniMaxAI/MiniMax-M2.5", "MiniMax M2.5"),
        ],
    },
    ProviderEntry {
        id: "dahl",
        name: "Dahl Inference",
        color: "#1E40AF",
        text_icon: "DH",
        alias: "dahl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("zai-org/GLM-5.3-Flash", "GLM-5.3 Flash"),
            (
                "deepseek-ai/DeepSeek-V4-Flash-0731",
                "DeepSeek V4 Flash 0731",
            ),
            ("MiniMaxAI/MiniMax-M2.7", "MiniMax M2.7"),
        ],
    },
    ProviderEntry {
        id: "deeprelay",
        name: "DeepRelay",
        color: "#4CC6F2",
        text_icon: "DR",
        alias: "deeprelay",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("kimi-k3.1-pro", "Kimi K3.1 Pro"),
            ("kimi-k3", "Kimi K3"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.3-flash", "GLM 5.3 Flash"),
            ("glm-5.2", "GLM 5.2"),
            ("qwen3.8-max", "Qwen 3.8 Max"),
            ("qwen3.8-flash", "Qwen 3.8 Flash"),
            ("qwen3.7-max", "Qwen 3.7 Max"),
            ("qwen3.7-plus", "Qwen 3.7 Plus"),
            ("qwen3.6-plus", "Qwen 3.6 Plus"),
            ("qwen3.5-9b", "Qwen 3.5 9B"),
            ("minimax-m3.1-flash", "MiniMax M3.1 Flash"),
            ("muse-spark-open-816b-a42b", "Muse Spark Open 816B-A42B"),
        ],
    },
    ProviderEntry {
        id: "deepseek",
        name: "DeepSeek",
        color: "#4D6BFE",
        text_icon: "DS",
        alias: "deepseek",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-pro-max", "DeepSeek V4 Pro Max"),
            ("deepseek-v4-pro-none", "DeepSeek V4 Pro No Thinking"),
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            (
                "deepseek-v4-flash-vision-exp",
                "DeepSeek V4 Flash Vision (Exp)",
            ),
            ("deepseek-chat", "DeepSeek V3.2 Chat"),
            ("deepseek-reasoner", "DeepSeek V3.2 Reasoner"),
        ],
    },
    ProviderEntry {
        id: "featherless",
        name: "Featherless",
        color: "#111827",
        text_icon: "FL",
        alias: "featherless",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-ai/DeepSeek-V4-Pro", "DeepSeek V4 Pro"),
            ("deepseek-ai/DeepSeek-V4-Flash", "DeepSeek V4 Flash"),
            ("zai-org/GLM-5.2", "GLM 5.2"),
            ("zai-org/GLM-5.1", "GLM 5.1"),
            ("moonshotai/Kimi-K2.7-Code", "Kimi K2.7 Code"),
            ("moonshotai/Kimi-K2.6", "Kimi K2.6"),
            ("moonshotai/Kimi-K2.5", "Kimi K2.5"),
        ],
    },
    ProviderEntry {
        id: "fireworks",
        name: "Fireworks AI",
        color: "#7B2EF2",
        text_icon: "FW",
        alias: "fireworks",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("accounts/fireworks/models/deepseek-v3p1", "DeepSeek V3.1"),
            (
                "accounts/fireworks/models/llama-v3p3-70b-instruct",
                "Llama 3.3 70B",
            ),
            ("accounts/fireworks/models/qwen3-235b-a22b", "Qwen3 235B"),
        ],
    },
    ProviderEntry {
        id: "glm-cn",
        name: "GLM (China)",
        color: "#DC2626",
        text_icon: "GC",
        alias: "glm-cn",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("glm-5.4", "GLM 5.4"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.3-flash", "GLM 5.3 Flash (Vision)"),
            ("glm-5.2", "GLM 5.2"),
            ("glm-5.1", "GLM 5.1"),
            ("glm-5-turbo", "GLM 5 Turbo"),
            ("glm-5", "GLM 5"),
            ("glm-4.7", "GLM-4.7"),
            ("glm-4.6v", "GLM 4.6V (Vision)"),
            ("glm-4.6", "GLM-4.6"),
            ("glm-4.5-air", "GLM-4.5-Air"),
        ],
    },
    ProviderEntry {
        id: "groq",
        name: "Groq",
        color: "#F55036",
        text_icon: "GQ",
        alias: "groq",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("llama-3.3-70b-versatile", "Llama 3.3 70B"),
            (
                "meta-llama/llama-4-maverick-17b-128e-instruct",
                "Llama 4 Maverick",
            ),
            ("qwen/qwen3-32b", "Qwen3 32B"),
            ("openai/gpt-oss-120b", "GPT-OSS 120B"),
        ],
    },
    ProviderEntry {
        id: "hyperbolic",
        name: "Hyperbolic",
        color: "#00D4FF",
        text_icon: "HY",
        alias: "hyperbolic",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("Qwen/QwQ-32B", "QwQ 32B"),
            ("deepseek-ai/DeepSeek-R1", "DeepSeek R1"),
            ("deepseek-ai/DeepSeek-V3", "DeepSeek V3"),
            ("meta-llama/Llama-3.3-70B-Instruct", "Llama 3.3 70B"),
            ("meta-llama/Llama-3.2-3B-Instruct", "Llama 3.2 3B"),
            ("Qwen/Qwen2.5-72B-Instruct", "Qwen 2.5 72B"),
            ("Qwen/Qwen2.5-Coder-32B-Instruct", "Qwen 2.5 Coder 32B"),
            ("NousResearch/Hermes-3-Llama-3.1-70B", "Hermes 3 70B"),
        ],
    },
    ProviderEntry {
        id: "llm7",
        name: "LLM7",
        color: "#7C3AED",
        text_icon: "L7",
        alias: "llm7",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gpt-5.5", "GPT-5.5 (LLM7)"),
            ("claude-opus-5", "Claude Opus 5 (LLM7)"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash (LLM7)"),
            ("grok-4.5", "Grok 4.5 (LLM7)"),
            ("kimi-k3", "Kimi K3 (LLM7)"),
        ],
    },
    ProviderEntry {
        id: "minimax-cn",
        name: "Minimax (China)",
        color: "#DC2626",
        text_icon: "MC",
        alias: "minimax-cn",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("MiniMax-M3.1-Flash", "MiniMax M3.1 Flash"),
            ("MiniMax-M3", "MiniMax M3"),
            ("MiniMax-M4", "MiniMax M4"),
            ("MiniMax-M2.7", "MiniMax M2.7"),
            ("MiniMax-M2.5", "MiniMax M2.5"),
            ("MiniMax-M2.1", "MiniMax M2.1"),
        ],
    },
    ProviderEntry {
        id: "minimax",
        name: "Minimax Coding",
        color: "#7C3AED",
        text_icon: "MM",
        alias: "minimax",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("MiniMax-M3.1-Flash", "MiniMax M3.1 Flash"),
            ("MiniMax-M3", "MiniMax M3"),
            ("MiniMax-M4", "MiniMax M4"),
            ("MiniMax-M2.7", "MiniMax M2.7"),
            ("MiniMax-M2.5", "MiniMax M2.5"),
            ("MiniMax-M2.1", "MiniMax M2.1"),
        ],
    },
    ProviderEntry {
        id: "mistral",
        name: "Mistral",
        color: "#FF7000",
        text_icon: "MI",
        alias: "mistral",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("mistral-large-latest", "Mistral Large 3"),
            ("codestral-latest", "Codestral"),
            ("mistral-medium-latest", "Mistral Medium 3"),
        ],
    },
    ProviderEntry {
        id: "morph",
        name: "Morph",
        color: "#14B8A6",
        text_icon: "MP",
        alias: "morph",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("morph-v3-large", "Morph v3 Large"),
            ("morph-v3-fast", "Morph v3 Fast"),
            ("morph-qwen35-397b", "Qwen 3.5 397B (Morph)"),
            ("morph-minimax27-230b", "MiniMax M2.7 (Morph)"),
            ("morph-qwen36-27b", "Qwen 3.6 27B (Morph)"),
            ("morph-dsv4flash", "DeepSeek V4 Flash (Morph)"),
        ],
    },
    ProviderEntry {
        id: "nebius",
        name: "Nebius AI",
        color: "#6C5CE7",
        text_icon: "NB",
        alias: "nebius",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[(
            "meta-llama/Llama-3.3-70B-Instruct",
            "Llama 3.3 70B Instruct",
        )],
    },
    ProviderEntry {
        id: "ollama-local",
        name: "Ollama Local",
        color: "#ffffffff",
        text_icon: "OL",
        alias: "ollama-local",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "openai",
        name: "OpenAI",
        color: "#10A37F",
        text_icon: "OA",
        alias: "openai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("gpt-5.5", "GPT-5.5"),
            ("gpt-5.4", "GPT-5.4"),
            ("gpt-5.4-mini", "GPT-5.4 Mini"),
            ("gpt-5.4-nano", "GPT-5.4 Nano"),
            ("gpt-5.2", "GPT-5.2"),
            ("gpt-5.1", "GPT-5.1"),
            ("gpt-5", "GPT-5"),
            ("gpt-5-mini", "GPT-5 Mini"),
            ("gpt-5-nano", "GPT-5 Nano"),
            ("gpt-4o", "GPT-4o"),
            ("gpt-4o-mini", "GPT-4o Mini"),
            ("gpt-4-turbo", "GPT-4 Turbo"),
            ("gpt-4.1", "GPT-4.1"),
            ("gpt-4.1-mini", "GPT-4.1 Mini"),
            ("gpt-4.1-nano", "GPT-4.1 Nano"),
        ],
    },
    ProviderEntry {
        id: "opencode-go",
        name: "OpenCode Go",
        color: "#E87040",
        text_icon: "OC",
        alias: "opencode-go",
        category: ProviderCategory::Apikey,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-flash", "DeepSeek Flash"),
            ("glm-5.3-flash", "GLM 5.3 Flash (Vision)"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.2", "GLM 5.2"),
            ("glm-5.1", "GLM 5.1"),
            ("glm-5", "GLM 5"),
            ("kimi-k2.7-code", "Kimi K2.7 Code"),
            ("kimi-k2.6", "Kimi K2.6"),
            ("kimi-k2.5", "Kimi K2.5"),
            ("kimi-k3", "Kimi K3"),
            ("kimi-k3.1-pro", "Kimi K3.1 Pro"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            (
                "deepseek-v4-flash-vision-exp",
                "DeepSeek V4 Flash Vision (Exp)",
            ),
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
        ],
    },
    ProviderEntry {
        id: "opencode-zen",
        name: "OpenCode Zen",
        color: "#E87040",
        text_icon: "OZ",
        alias: "ocz",
        category: ProviderCategory::Apikey,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("claude-fable-5", "Claude Fable 5"),
            ("claude-opus-5", "Claude Opus 5"),
            ("claude-opus-4-8", "Claude Opus 4.8"),
            ("claude-opus-4-7", "Claude Opus 4.7"),
            ("claude-opus-4-6", "Claude Opus 4.6"),
            ("claude-opus-4-5", "Claude Opus 4.5"),
            ("claude-sonnet-5", "Claude Sonnet 5"),
            ("claude-sonnet-4-6", "Claude Sonnet 4.6"),
            ("claude-sonnet-4-5", "Claude Sonnet 4.5"),
            ("claude-sonnet-4", "Claude Sonnet 4"),
            ("claude-haiku-4-5", "Claude Haiku 4.5"),
            ("gemini-3.6-flash", "Gemini 3.6 Flash"),
            ("gemini-3.8-flash", "Gemini 3.8 Flash"),
            ("gemini-3.7-flash", "Gemini 3.7 Flash"),
            ("gemini-3.5-flash-lite", "Gemini 3.5 Flash Lite"),
        ],
    },
    ProviderEntry {
        id: "opendesign-go",
        name: "OpenDesign Go",
        color: "#733CEB",
        text_icon: "OD",
        alias: "opendesign-go",
        category: ProviderCategory::Apikey,
        oauth: true,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            (
                "deepseek-v4-flash-vision-exp",
                "DeepSeek V4 Flash Vision (Exp)",
            ),
            ("glm-5.3-flashx", "GLM-5.3 Flash-X"),
            ("glm-5.3-flash", "GLM-5.3 Flash"),
            ("glm-5.2", "GLM-5.2"),
            ("kimi-k3", "Kimi K3"),
            ("kimi-k2.7-code", "Kimi K2.7 Code"),
            ("mimo-v2.6-flash", "MiMo V2.6 Flash"),
            ("mimo-v2.6-pro", "MiMo V2.6 Pro"),
            ("qwen3.7-max", "Qwen3.7 Max"),
            ("hy4-preview", "Hy4 Preview"),
            ("gpt-6.1-sol", "GPT 6.1 Sol"),
            ("gpt-6-sol", "GPT 6 Sol"),
        ],
    },
    ProviderEntry {
        id: "perplexity-agent",
        name: "Perplexity Agent",
        color: "#20808D",
        text_icon: "PA",
        alias: "perplexity-agent",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("perplexity/sonar", "Perplexity Sonar"),
            ("openai/gpt-5.5", "GPT-5.5"),
            ("openai/gpt-5.4", "GPT-5.4"),
            ("openai/gpt-5.4-mini", "GPT-5.4 Mini"),
            ("anthropic/claude-sonnet-4-6", "Claude Sonnet 4.6"),
            ("anthropic/claude-opus-4-8", "Claude Opus 4.8"),
            ("google/gemini-3.1-pro-preview", "Gemini 3.1 Pro"),
            ("xai/grok-4.20-reasoning", "Grok 4.20 Reasoning"),
            ("perplexity/glm-5.2", "GLM 5.2"),
            ("perplexity/kimi-k2.7-code", "Kimi K2.7 Code"),
            ("nvidia/nemotron-3-super-120b-a12b", "Nemotron 3 Super 120B"),
        ],
    },
    ProviderEntry {
        id: "perplexity",
        name: "Perplexity",
        color: "#20808D",
        text_icon: "PP",
        alias: "perplexity",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[("sonar-pro", "Sonar Pro"), ("sonar", "Sonar")],
    },
    ProviderEntry {
        id: "qwencloud",
        name: "QwenCloud",
        color: "#8B3DFE",
        text_icon: "QC",
        alias: "qwencloud",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("auto", "Auto"),
            ("qwen4-max", "Qwen4 Max"),
            ("qwen4-max-preview", "Qwen4 Max Preview"),
            ("qwen3.8-max", "Qwen3.8 Max"),
            ("qwen3.8-flash", "Qwen3.8 Flash"),
            ("qwen3.7-max", "Qwen3.7 Max"),
            ("qwen3.7-plus", "Qwen3.7 Plus"),
            ("qwen3.6-flash", "Qwen3.6 Flash"),
            ("glm-5.3", "GLM 5.3"),
            ("glm-5.2", "GLM 5.2"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-pro-0813", "DeepSeek V4 Pro 0813"),
            ("deepseek-v4-flash-0731", "DeepSeek V4 Flash 0731"),
            ("deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
            ("deepseek-v4.1-flash-1017", "DeepSeek V4.1 Flash 1017"),
        ],
    },
    ProviderEntry {
        id: "runcrate",
        name: "Runcrate",
        color: "#1A2B79",
        text_icon: "RC",
        alias: "runcrate",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-ai/DeepSeek-V4.1-Flash", "DeepSeek V4.1 Flash"),
            (
                "deepseek-ai/DeepSeek-V4.1-Flash-1017",
                "DeepSeek V4.1 Flash 1017",
            ),
            ("zai-org/GLM-5.3", "GLM 5.3"),
            ("zai-org/GLM-5.3-Flash", "GLM 5.3 Flash"),
            ("Qwen/Qwen3.8-Flash", "Qwen3.8 Flash"),
            ("openai/gpt-oss-120b", "gpt-oss 120B"),
        ],
    },
    ProviderEntry {
        id: "sensenova-intl",
        name: "SenseNova (Intl)",
        color: "#5B5CE2",
        text_icon: "SN",
        alias: "sensenova-intl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("sensenova-6.8-flash", "SenseNova 6.8 Flash"),
            ("sensenova-6.8-flash-lite", "SenseNova 6.8 Flash Lite"),
            ("sensenova-6.7-flash-lite", "SenseNova 6.7 Flash Lite"),
        ],
    },
    ProviderEntry {
        id: "sensenova",
        name: "SenseNova",
        color: "#5B5CE2",
        text_icon: "SN",
        alias: "sensenova",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("sensenova-6.8-flash", "SenseNova 6.8 Flash"),
            ("sensenova-6.8-flash-lite", "SenseNova 6.8 Flash Lite"),
            ("deepseek-flash", "DeepSeek V4.1 Flash"),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("glm-5.3", "GLM-5.3"),
            ("glm-5.2", "GLM-5.2"),
            ("kimi-k3", "Kimi K3"),
        ],
    },
    ProviderEntry {
        id: "siliconflow",
        name: "SiliconFlow",
        color: "#5B6EF5",
        text_icon: "SF",
        alias: "siliconflow",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-ai/DeepSeek-V4-Pro", "DeepSeek V4 Pro"),
            ("deepseek-ai/DeepSeek-V4-Flash", "DeepSeek V4 Flash"),
            ("deepseek-ai/DeepSeek-V3.2", "DeepSeek V3.2"),
            ("deepseek-ai/DeepSeek-V3.2-Exp", "DeepSeek V3.2 Exp"),
            ("deepseek-ai/DeepSeek-V3.1", "DeepSeek V3.1"),
            (
                "deepseek-ai/DeepSeek-V3.1-Terminus",
                "DeepSeek V3.1 Terminus",
            ),
            ("deepseek-ai/DeepSeek-R1", "DeepSeek R1"),
            ("Qwen/Qwen3.5-397B-A17B", "Qwen 3.5 397B A17B"),
            ("Qwen/Qwen3.5-122B-A10B", "Qwen 3.5 122B A10B"),
            ("zai-org/GLM-5.1", "GLM 5.1"),
            ("zai-org/GLM-5", "GLM 5"),
            ("moonshotai/Kimi-K2.6", "Kimi K2.6"),
            ("moonshotai/Kimi-K2.5", "Kimi K2.5"),
            ("openai/gpt-oss-120b", "GPT OSS 120B"),
            ("MiniMaxAI/MiniMax-M2.5", "MiniMax M2.5"),
        ],
    },
    ProviderEntry {
        id: "synthetic",
        name: "Synthetic",
        color: "#111827",
        text_icon: "SY",
        alias: "synthetic",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("hf:zai-org/GLM-5.3", "GLM 5.3"),
            ("hf:zai-org/GLM-5.3-Flash", "GLM 5.3 Flash"),
            ("hf:zai-org/GLM-4.7-Flash", "GLM 4.7 Flash"),
            ("hf:moonshotai/Kimi-K3", "Kimi K3"),
            ("hf:deepseek-ai/DeepSeek-V4.1-Flash", "DeepSeek V4.1 Flash"),
            (
                "hf:deepseek-ai/DeepSeek-V4.1-Flash-1017",
                "DeepSeek V4.1 Flash 1017",
            ),
            ("hf:Qwen/Qwen3.8-27B", "Qwen3.8 27B"),
            ("hf:openai/gpt-oss-120b", "GPT-OSS 120B"),
            (
                "hf:nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-NVFP4",
                "Nemotron 3 Super 120B",
            ),
        ],
    },
    ProviderEntry {
        id: "tencent",
        name: "Tencent Hunyuan",
        color: "#0052D9",
        text_icon: "HY",
        alias: "hunyuan",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("hunyuan-turbos-latest", "Hunyuan TurboS Latest"),
            ("hunyuan-t1-latest", "Hunyuan T1 Latest"),
        ],
    },
    ProviderEntry {
        id: "together",
        name: "Together AI",
        color: "#0F6FFF",
        text_icon: "TG",
        alias: "together",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            (
                "meta-llama/Llama-3.3-70B-Instruct-Turbo",
                "Llama 3.3 70B Turbo",
            ),
            ("deepseek-ai/DeepSeek-R1", "DeepSeek R1"),
            ("Qwen/Qwen3-235B-A22B", "Qwen3 235B"),
            (
                "meta-llama/Llama-4-Maverick-17B-128E-Instruct-FP8",
                "Llama 4 Maverick",
            ),
        ],
    },
    ProviderEntry {
        id: "tokenharbor",
        name: "Token Harbor",
        color: "#0F766E",
        text_icon: "TH",
        alias: "tokenharbor",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("claude-opus-5.5", "Claude Opus 5.5"),
            ("claude-sonnet-5", "Claude Sonnet 5"),
            ("gpt-6-astra", "GPT-6 Astra"),
            ("gpt-6-sol", "GPT-6 Sol"),
            ("deepseek-v4.1-flash:free", "DeepSeek V4.1 Flash (Free)"),
            ("grok-4.7", "Grok 4.7"),
        ],
    },
    ProviderEntry {
        id: "tokenrouter",
        name: "TokenRouter",
        color: "#0EA5E9",
        text_icon: "TR",
        alias: "tokenrouter",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("anthropic/claude-haiku-4.5", "Claude Haiku 4.5"),
            ("anthropic/claude-sonnet-4.6", "Claude Sonnet 4.6"),
            ("anthropic/claude-opus-4.8", "Claude Opus 4.8"),
            ("anthropic/claude-opus-4.8-fast", "Claude Opus 4.8 Fast"),
            ("openai/gpt-5.4", "Gpt 5.4"),
            ("openai/gpt-5.4-mini", "Gpt 5.4 Mini"),
            ("openai/gpt-5.4-pro", "Gpt 5.4 Pro"),
            ("openai/gpt-5.5", "Gpt 5.5"),
            ("openai/gpt-5.6-sol", "Gpt 5.6 Sol"),
            ("google/gemini-3.5-flash", "Gemini 3.5 Flash"),
            ("google/gemini-3.6-flash", "Gemini 3.6 Flash"),
            ("deepseek/deepseek-v4-flash", "Deepseek V4 Flash"),
            ("deepseek/deepseek-v4-pro", "Deepseek V4 Pro"),
            ("qwen/qwen3-coder-next", "Qwen3 Coder Next"),
            ("qwen/qwen3.7-max", "Qwen3.7 Max"),
        ],
    },
    ProviderEntry {
        id: "venice",
        name: "Venice AI",
        color: "#DC2626",
        text_icon: "VE",
        alias: "venice",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("venice-uncensored-1-2", "Venice Uncensored 1.2"),
            ("zai-org-glm-5", "GLM-5"),
            ("qwen3-235b-a22b-instruct-2507", "Qwen3 235B A22B Instruct"),
            (
                "qwen3-coder-480b-a35b-instruct-turbo",
                "Qwen3 Coder 480B A35B Turbo",
            ),
            ("qwen3-vl-235b-a22b", "Qwen3 VL 235B A22B"),
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("llama-3.3-70b", "Llama 3.3 70B"),
            ("hermes-3-llama-3.1-405b", "Hermes 3 Llama 3.1 405B"),
            ("mistral-small-3-2-24b-instruct", "Mistral Small 3.2 24B"),
        ],
    },
    ProviderEntry {
        id: "vercel-ai-gateway",
        name: "Vercel AI Gateway",
        color: "#111827",
        text_icon: "VG",
        alias: "vercel-ai-gateway",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "vertex-partner",
        name: "Vertex Partner",
        color: "#34A853",
        text_icon: "VP",
        alias: "vertex-partner",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("deepseek-ai/deepseek-v3.2-maas", "DeepSeek V3.2 (Vertex)"),
            (
                "qwen/qwen3-next-80b-a3b-thinking-maas",
                "Qwen3 Next 80B Thinking (Vertex)",
            ),
            (
                "qwen/qwen3-next-80b-a3b-instruct-maas",
                "Qwen3 Next 80B Instruct (Vertex)",
            ),
            ("zai-org/glm-5-maas", "GLM-5 (Vertex)"),
        ],
    },
    ProviderEntry {
        id: "volcengine-ark",
        name: "Volcengine Ark",
        color: "#1677FF",
        text_icon: "ARK",
        alias: "volcengine-ark",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("Doubao-Seed-2.0-Code", "Doubao-Seed-2.0-Code"),
            ("Doubao-Seed-2.0-pro", "Doubao-Seed-2.0-pro"),
            ("Doubao-Seed-2.0-lite", "Doubao-Seed-2.0-lite"),
            ("Doubao-Seed-Code", "Doubao-Seed-Code"),
            ("DeepSeek-V4-Flash", "DeepSeek-V4-Flash"),
            ("DeepSeek-V4-Pro", "DeepSeek-V4-Pro"),
            ("GLM-5.1", "GLM-5.1"),
            ("MiniMax-M2.7", "MiniMax-M2.7"),
            ("Kimi-K2.6", "Kimi-K2.6"),
        ],
    },
    ProviderEntry {
        id: "xiaomi-tokenplan",
        name: "Xiaomi MiMo (Token Plan)",
        color: "#FF6700",
        text_icon: "XT",
        alias: "xiaomi-tokenplan",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("mimo-v2.6-pro", "MiMo V2.6 Pro"),
            ("mimo-v2.6-flash", "MiMo V2.6 Flash"),
        ],
    },
    ProviderEntry {
        id: "deepseek-web",
        name: "DeepSeek Web",
        color: "#4D6BFE",
        text_icon: "DS",
        alias: "deepseek-web",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[
            ("deepseek-v4-pro", "DeepSeek V4 Pro"),
            ("deepseek-v4-pro-think", "DeepSeek V4 Pro Think"),
            ("deepseek-v4-pro-search", "DeepSeek V4 Pro Search"),
            (
                "deepseek-v4-pro-think-search",
                "DeepSeek V4 Pro Think+Search",
            ),
            ("deepseek-v4-flash", "DeepSeek V4 Flash"),
            ("deepseek-v4-flash-think", "DeepSeek V4 Flash Think"),
            ("deepseek-v4-flash-search", "DeepSeek V4 Flash Search"),
            (
                "deepseek-v4-flash-think-search",
                "DeepSeek V4 Flash Think+Search",
            ),
            ("deepseek-chat", "DeepSeek Chat"),
            ("deepseek-reasoner", "DeepSeek Reasoner"),
            ("DeepSeek-R1", "DeepSeek R1"),
            ("DeepSeek-R1-Search", "DeepSeek R1 Search"),
            ("DeepSeek-V3.2", "DeepSeek V3.2"),
            ("DeepSeek-Search", "DeepSeek Search"),
        ],
    },
    ProviderEntry {
        id: "assemblyai",
        name: "AssemblyAI",
        color: "#0062FF",
        text_icon: "AA",
        alias: "assemblyai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "aws-polly",
        name: "AWS Polly",
        color: "#FF9900",
        text_icon: "PL",
        alias: "polly",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("standard", "Standard"),
            ("neural", "Neural"),
            ("long-form", "Long-form"),
            ("generative", "Generative"),
        ],
    },
    ProviderEntry {
        id: "black-forest-labs",
        name: "Black Forest Labs",
        color: "#111827",
        text_icon: "BF",
        alias: "black-forest-labs",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "brave-search",
        name: "Brave Search",
        color: "#FB542B",
        text_icon: "BR",
        alias: "brave",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "chatgpt-web",
        name: "ChatGPT Web",
        color: "#10A37F",
        text_icon: "CG",
        alias: "chatgpt-web",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[
            ("gpt-5-6", "GPT-5.6 Sol — Instant"),
            ("gpt-5-6-thinking", "GPT-5.6 Sol — Thinking"),
            ("gpt-5-6-pro", "GPT-5.6 Sol — Pro"),
            ("gpt-5.6-luna-free", "GPT-5.6 Luna — Free"),
            ("gpt-5.6-luna-free-thinking", "GPT-5.6 Luna — Free Thinking"),
            ("gpt-5-5-instant", "GPT-5.5 — Instant"),
            ("gpt-5-5-thinking", "GPT-5.5 — Thinking"),
            ("gpt-5-5-pro", "GPT-5.5 — Pro"),
        ],
    },
    ProviderEntry {
        id: "comfyui",
        name: "ComfyUI",
        color: "#4CAF50",
        text_icon: "CF",
        alias: "comfyui",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "deepgram",
        name: "Deepgram",
        color: "#13EF93",
        text_icon: "DG",
        alias: "deepgram",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "desearch",
        name: "Desearch",
        color: "#1E4094",
        text_icon: "DS",
        alias: "desearch",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "edge-tts",
        name: "Edge TTS",
        color: "#0078D4",
        text_icon: "ET",
        alias: "edge-tts",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "elevenlabs",
        name: "ElevenLabs",
        color: "#6C47FF",
        text_icon: "EL",
        alias: "el",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "exa",
        name: "Exa",
        color: "#2563EB",
        text_icon: "EX",
        alias: "exa",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "fal-ai",
        name: "Fal.ai",
        color: "#2563EB",
        text_icon: "FL",
        alias: "fal-ai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "firecrawl",
        name: "Firecrawl",
        color: "#F59E0B",
        text_icon: "FC",
        alias: "firecrawl",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "fish-audio",
        name: "Fish Audio",
        color: "#1E9BF0",
        text_icon: "FA",
        alias: "fish",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("s2.1-pro-free", "S2.1 Pro Free"),
            ("s2.1-pro", "S2.1 Pro"),
            ("s2-pro", "S2 Pro"),
            ("s1", "S1"),
        ],
    },
    ProviderEntry {
        id: "gemini-web",
        name: "Gemini Web",
        color: "#4285F4",
        text_icon: "GW",
        alias: "gemini-web",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[
            ("gemini-3.1-pro", "Gemini 3.1 Pro"),
            ("gemini-3.7-flash", "Gemini 3.7 Flash"),
            ("gemini-3.1-flash-lite", "Gemini 3.1 Flash-Lite"),
        ],
    },
    ProviderEntry {
        id: "google-pse",
        name: "Google PSE",
        color: "#4285F4",
        text_icon: "GP",
        alias: "gpse",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "google-tts",
        name: "Google TTS",
        color: "#4285F4",
        text_icon: "GT",
        alias: "google-tts",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "grok-web",
        name: "Grok Web (Subscription)",
        color: "#1DA1F2",
        text_icon: "GW",
        alias: "grok-web",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[
            ("grok-3", "Grok 3"),
            ("grok-3-mini", "Grok 3 Mini (Thinking)"),
            ("grok-3-thinking", "Grok 3 Thinking"),
            ("grok-4", "Grok 4"),
            ("grok-4-mini", "Grok 4 Mini (Thinking)"),
            ("grok-4-thinking", "Grok 4 Thinking"),
            ("grok-4-heavy", "Grok 4 Heavy (SuperGrok)"),
            ("grok-4.1-mini", "Grok 4.1 Mini (Thinking)"),
            ("grok-4.1-fast", "Grok 4.1 Fast"),
            ("grok-4.1-expert", "Grok 4.1 Expert"),
            ("grok-4.1-thinking", "Grok 4.1 Thinking"),
            ("grok-4.2", "Grok 4.2 (4.20 Beta)"),
        ],
    },
    ProviderEntry {
        id: "huggingface",
        name: "HuggingFace",
        color: "#FFD21E",
        text_icon: "HF",
        alias: "huggingface",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "inworld",
        name: "Inworld TTS",
        color: "#FF6B6B",
        text_icon: "IW",
        alias: "inworld",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("inworld-tts-1.5-mini", "Inworld TTS 1.5 Mini ($0.01/min)"),
            ("inworld-tts-1.5-max", "Inworld TTS 1.5 Max ($0.025/min)"),
        ],
    },
    ProviderEntry {
        id: "jina-ai",
        name: "Jina AI",
        color: "#2563EB",
        text_icon: "JA",
        alias: "jina",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[
            ("jina-embeddings-v3", "Jina Embeddings v3"),
            ("jina-embeddings-v2-base-en", "Jina Embeddings v2 Base EN"),
            (
                "jina-embeddings-v2-base-code",
                "Jina Embeddings v2 Base Code",
            ),
        ],
    },
    ProviderEntry {
        id: "jina-reader",
        name: "Jina Reader",
        color: "#000000",
        text_icon: "JR",
        alias: "jina-reader",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "linkup",
        name: "Linkup",
        color: "#0EA5E9",
        text_icon: "LK",
        alias: "linkup",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "local-device",
        name: "Local Device",
        color: "#64748B",
        text_icon: "LD",
        alias: "local-device",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "muse-web",
        name: "Muse Web",
        color: "#7C3AED",
        text_icon: "MU",
        alias: "muse",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[("muse-chat", "Muse Chat")],
    },
    ProviderEntry {
        id: "nace",
        name: "Nace Drex",
        color: "#1D1D16",
        text_icon: "DX",
        alias: "nace",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "nanobanana",
        name: "NanoBanana API",
        color: "#FFD700",
        text_icon: "🍌",
        alias: "nanobanana",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "ollama-search",
        name: "Ollama Search",
        color: "#ffffff",
        text_icon: "OL",
        alias: "ollama-search",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "recraft",
        name: "Recraft",
        color: "#EC4899",
        text_icon: "RC",
        alias: "recraft",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "runwayml",
        name: "Runway ML",
        color: "#000000",
        text_icon: "RW",
        alias: "runwayml",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "sdwebui",
        name: "SD WebUI",
        color: "#FF7043",
        text_icon: "SD",
        alias: "sdwebui",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "searchapi",
        name: "SearchAPI",
        color: "#0EA5A4",
        text_icon: "SA",
        alias: "searchapi",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "searxng",
        name: "SearXNG",
        color: "#3B82F6",
        text_icon: "SX",
        alias: "searxng",
        category: ProviderCategory::FreeTier,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "selfhosted-embedding",
        name: "Self-hosted Embedding",
        color: "#ffffffff",
        text_icon: "SE",
        alias: "selfhosted-embedding",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "selfhosted-stt",
        name: "Self-hosted STT",
        color: "#ffffffff",
        text_icon: "ST",
        alias: "selfhosted-stt",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "selfhosted-tts",
        name: "Self-hosted TTS",
        color: "#ffffffff",
        text_icon: "TT",
        alias: "selfhosted-tts",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "serper",
        name: "Serper",
        color: "#4F46E5",
        text_icon: "SP",
        alias: "serper",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "stability-ai",
        name: "Stability AI",
        color: "#8B5CF6",
        text_icon: "SA",
        alias: "stability-ai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "tavily",
        name: "Tavily",
        color: "#5B21B6",
        text_icon: "TV",
        alias: "tavily",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "tinyfish",
        name: "TinyFish",
        color: "#FF6700",
        text_icon: "TF",
        alias: "tinyfish",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "topaz",
        name: "Topaz",
        color: "#059669",
        text_icon: "TP",
        alias: "topaz",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "uc-web",
        name: "UC Web",
        color: "#F43F5E",
        text_icon: "UC",
        alias: "uc",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "v1m",
        name: "v1m (System One)",
        color: "#6366F1",
        text_icon: "V1",
        alias: "v1m",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "veoaifree-web",
        name: "Veo AI Free Web",
        color: "#EA4335",
        text_icon: "VF",
        alias: "veo-free",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "voyage-ai",
        name: "Voyage AI",
        color: "#0EA5E9",
        text_icon: "VG",
        alias: "voyage-ai",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "xquik",
        name: "Xquik",
        color: "#5C3327",
        text_icon: "XQ",
        alias: "xquik",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "youcom",
        name: "You.com Search",
        color: "#7C3AED",
        text_icon: "YC",
        alias: "youcom",
        category: ProviderCategory::Apikey,
        oauth: false,
        apikey: true,
        no_auth: false,
        models: &[],
    },
    ProviderEntry {
        id: "perplexity-web",
        name: "Perplexity Web (Pro/Max)",
        color: "#20808D",
        text_icon: "PW",
        alias: "perplexity-web",
        category: ProviderCategory::WebCookie,
        oauth: false,
        apikey: false,
        no_auth: false,
        models: &[
            ("pplx-auto", "Perplexity Auto (Free)"),
            ("pplx-sonar", "Perplexity Sonar"),
            ("pplx-gpt", "GPT-5.4 (via Perplexity)"),
            ("pplx-gemini", "Gemini 3.1 Pro (via Perplexity)"),
            ("pplx-sonnet", "Claude Sonnet 4.6 (via Perplexity)"),
            ("pplx-opus", "Claude Opus 4.6 (via Perplexity)"),
            ("pplx-nemotron", "Nemotron 3 Super (via Perplexity)"),
        ],
    },
];

// ---------------------------------------------------------------------------
// Komponen bersama provider (setara ProviderIcon.vue + kartu provider).

#[component]
pub(crate) fn ProviderCard(
    entry: &'static ProviderEntry,
    connected: i64,
    errors: i64,
    #[prop(default = String::new(), into)] error_code: String,
    #[prop(default = String::new(), into)] error_time: String,
    #[prop(default = false)] all_disabled: bool,
    #[prop(default = false)] show_toggle: bool,
    #[prop(default = String::new(), into)] badge_label: String,
    #[prop(default = Vec::new())] conn_ids: Vec<String>,
    #[prop(default = Callback::new(|_| {}))] on_toggle_success: Callback<()>,
) -> impl IntoView {
    let bg = icon_bg(entry.color);
    let fb = entry.text_icon.to_string();
    let src = provider_icon_path(entry);
    let name = entry.name.to_string();
    let id = entry.id.to_string();
    let color = entry.color.to_string();
    let kind_badge = if id.starts_with("openai-compatible-") {
        "Chat".to_string()
    } else if id.starts_with("anthropic-compatible-") {
        "Messages".to_string()
    } else {
        String::new()
    };
    let (checked, set_checked) = signal(!all_disabled);
    let has_badge = !badge_label.is_empty();
    let badge_txt = badge_label.clone();
    view! {
        <div class="group relative min-w-0">
            <a href=format!("/dashboard/providers/{id}") class="block">
                <Card pad=Pad::Xs class=format!("h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer {}", if all_disabled { "opacity-50" } else { "" })>
                    <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                        <div class="flex min-w-0 items-center gap-3">
                            <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" style=format!("background-color:{bg}")>
                                <ProviderIconImg src=src alt=name.clone() size=30 class="object-contain rounded-lg max-w-[30px] max-h-[30px]" fallback_text=fb fallback_color=color />
                            </div>
                            <div class="min-w-0">
                                <h3 class="truncate font-semibold">{name.clone()}</h3>
                                <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                                    {all_disabled.then(|| view! {
                                        <Badge variant=BadgeVariant::Default>
                                            <span class="flex items-center gap-1">
                                                <span class="material-symbols-outlined text-[12px]">"pause_circle"</span>"Disabled"
                                            </span>
                                        </Badge>
                                    })}
                                    {(!all_disabled && has_badge).then(|| view! {
                                        <Badge variant=BadgeVariant::Success dot=true>{badge_txt.clone()}</Badge>
                                    })}
                                    {(!all_disabled && !has_badge && connected > 0).then(|| view! {
                                        <Badge variant=BadgeVariant::Success dot=true>{format!("{connected} Connected")}</Badge>
                                    })}
                                    {(!all_disabled && errors > 0).then(|| view! {
                                        <Badge variant=BadgeVariant::Error dot=true>
                                            {(if error_code.is_empty() { format!("{errors} Error") } else { format!("{errors} Error ({error_code})") })}
                                        </Badge>
                                    })}
                                    {(!all_disabled && connected == 0 && errors == 0 && !has_badge).then(|| view! {
                                        <span class="text-text-muted">"No connections"</span>
                                    })}
                                    {(!kind_badge.is_empty()).then(|| view! { <Badge variant=BadgeVariant::Default>{kind_badge.clone()}</Badge> })}
                                    {(!error_time.is_empty()).then(|| view! { <span class="text-text-muted">{error_time.clone()}</span> })}
                                </div>
                            </div>
                        </div>
                    </div>
                </Card>
            </a>
            {show_toggle.then(|| view! {
                <div class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
                    // ponytail: toggle kartu kini nyata per connection dengan rollback checked.
                    <ToggleBtn checked=checked small=true title=if all_disabled { "Enable provider".to_string() } else { "Disable provider".to_string() } on_change=Callback::new(move |v: bool| {
                        let old = checked.get_untracked();
                        set_checked.set(v);
                        if conn_ids.is_empty() {
                            return;
                        }
                        let ids = conn_ids.clone();
                        leptos::task::spawn_local(async move {
                            for id in &ids {
                                let result = crate::api::put_json(&format!("/api/connections/{id}"), &serde_json::json!({"isActive": v})).await;
                                if result.is_err() {
                                    set_checked.set(old);
                                    return;
                                }
                            }
                            on_toggle_success.run(());
                        });
                    }) />
                </div>
            })}
        </div>
    }
}
