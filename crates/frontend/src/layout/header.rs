use leptos::prelude::*;
use leptos_router::{
    components::A,
    hooks::{use_location, use_navigate},
};
use serde_json::json;

use crate::layout::auth_layout::PreviewThemeToggle;
use crate::layout::sidebar::PreviewButton;

struct MediaKind {
    id: &'static str,
    label: &'static str,
    icon: &'static str,
}

const MEDIA_PROVIDER_KINDS: &[MediaKind] = &[
    MediaKind {
        id: "embedding",
        label: "Embedding",
        icon: "data_array",
    },
    MediaKind {
        id: "image",
        label: "Text to Image",
        icon: "brush",
    },
    MediaKind {
        id: "imageToText",
        label: "Image to Text",
        icon: "image_search",
    },
    MediaKind {
        id: "tts",
        label: "Text To Speech",
        icon: "record_voice_over",
    },
    MediaKind {
        id: "stt",
        label: "Speech To Text",
        icon: "mic",
    },
    MediaKind {
        id: "webSearch",
        label: "Web Search",
        icon: "travel_explore",
    },
    MediaKind {
        id: "webFetch",
        label: "Web Fetch",
        icon: "language",
    },
    MediaKind {
        id: "video",
        label: "Video",
        icon: "movie",
    },
    MediaKind {
        id: "music",
        label: "Music",
        icon: "music_note",
    },
    MediaKind {
        id: "systemone",
        label: "System One",
        icon: "psychology",
    },
];

#[derive(Clone, Default, PartialEq)]
struct Crumb {
    label: String,
    href: Option<String>,
    image: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
struct PageInfo {
    title: String,
    description: String,
    icon: Option<&'static str>,
    breadcrumbs: Vec<Crumb>,
}

fn get_provider_icon_src(provider_id: &str) -> String {
    format!("/providers/{}.png", provider_id.to_lowercase())
}

// ponytail: translate() asal = runtime i18n DOM (src/i18n/runtime.js, Fase 6/7). Identitas untuk sekarang.
fn translate(text: &str) -> &str {
    text
}

fn segment_after(pathname: &str, marker: &str) -> Option<String> {
    let start = pathname.find(marker)? + marker.len();
    let rest = &pathname[start..];
    let end = rest.find('/').unwrap_or(rest.len());
    let segment = &rest[..end];
    if segment.is_empty() {
        None
    } else {
        Some(segment.to_string())
    }
}

fn get_page_info(pathname: &str) -> PageInfo {
    if pathname.is_empty() {
        return PageInfo::default();
    }

    // Detail media: /media-providers/:kind/:provider
    if let Some(kind_id) = segment_after(pathname, "/media-providers/") {
        if let Some(provider_id) =
            segment_after(pathname, &format!("/media-providers/{}/", kind_id))
        {
            // ponytail: AI_PROVIDERS asal dari registry open-sse (Fase 4). Sampai registry .js tersedia, detail provider tampilkan id mentah (sama seperti fallback asal provider?.name || providerId).
            let kind_label = MEDIA_PROVIDER_KINDS
                .iter()
                .find(|k| k.id == kind_id)
                .map(|k| k.label.to_string())
                .unwrap_or_else(|| kind_id.clone());
            let kind_href = format!("/dashboard/media-providers/{}", kind_id);
            return PageInfo {
                title: provider_id.clone(),
                description: String::new(),
                icon: None,
                breadcrumbs: vec![
                    Crumb {
                        label: "Media Providers".to_string(),
                        href: Some(kind_href.clone()),
                        image: None,
                    },
                    Crumb {
                        label: kind_label,
                        href: Some(kind_href),
                        image: None,
                    },
                    Crumb {
                        label: provider_id.clone(),
                        href: None,
                        image: Some(get_provider_icon_src(&provider_id)),
                    },
                ],
            };
        }
    }

    // Kind media: /media-providers/:kind
    if let Some(kind_id) = segment_after(pathname, "/media-providers/") {
        let kind = MEDIA_PROVIDER_KINDS.iter().find(|k| k.id == kind_id);
        let label = kind.map(|k| k.label).unwrap_or(kind_id.as_str());
        return PageInfo {
            title: label.to_string(),
            description: format!("Manage your {} providers", label),
            icon: Some(kind.map(|k| k.icon).unwrap_or("perm_media")),
            breadcrumbs: Vec::new(),
        };
    }

    // Detail provider: /providers/:id — registry kosong (ponytail di atas) → fallback ke daftar Providers.
    if pathname.contains("/providers") && !pathname.contains("/media-providers") {
        return PageInfo {
            title: "Providers".to_string(),
            description: "Manage your AI provider connections".to_string(),
            icon: Some("dns"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/combos") {
        return PageInfo {
            title: "Combos".to_string(),
            description: "Model combos with fallback".to_string(),
            icon: Some("layers"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/usage") {
        return PageInfo {
            title: "Usage & Analytics".to_string(),
            description: "Monitor your API usage, token consumption, and request logs".to_string(),
            icon: Some("bar_chart"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/auth-files") {
        return PageInfo {
            title: "Auth Files".to_string(),
            description: "Map provider credentials stored in the local database".to_string(),
            icon: Some("vpn_key"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/quota") {
        return PageInfo {
            title: "Quota Tracker".to_string(),
            description: "Track and manage your API quota limits".to_string(),
            icon: Some("data_usage"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/mitm") {
        return PageInfo {
            title: "MITM Proxy".to_string(),
            description: "Intercept CLI tool traffic and route through 9Router".to_string(),
            icon: Some("security"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/token-saver") {
        return PageInfo {
            title: "Token Saver".to_string(),
            description: "Compress prompts and outputs to save tokens".to_string(),
            icon: Some("savings"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/cli-tools") {
        return PageInfo {
            title: "CLI Tools".to_string(),
            description: "Configure CLI tools".to_string(),
            icon: Some("terminal"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/proxy-pools") {
        return PageInfo {
            title: "Proxy Pools".to_string(),
            description: "Manage your proxy pool configurations".to_string(),
            icon: Some("lan"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/skills") {
        return PageInfo {
            title: "Agent Skills".to_string(),
            description: "Copy a link and paste to your AI to use 9Router — no install needed"
                .to_string(),
            icon: Some("extension"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/endpoint") {
        return PageInfo {
            title: "Endpoint".to_string(),
            description: "API endpoint configuration".to_string(),
            icon: Some("api"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/settings/pricing") {
        return PageInfo {
            title: "Pricing".to_string(),
            description: "Configure pricing rates for cost tracking".to_string(),
            icon: Some("payments"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/profile") {
        return PageInfo {
            title: "Settings".to_string(),
            description: "Manage your preferences".to_string(),
            icon: Some("settings"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/translator") {
        return PageInfo {
            title: "Translator".to_string(),
            description: "Debug translation flow between formats".to_string(),
            icon: Some("translate"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname.contains("/console-log") {
        return PageInfo {
            title: "Console Log".to_string(),
            description: "Live server console output".to_string(),
            icon: Some("monitor"),
            breadcrumbs: Vec::new(),
        };
    }
    if pathname == "/dashboard" {
        return PageInfo {
            title: "Endpoint".to_string(),
            description: "API endpoint configuration".to_string(),
            icon: Some("api"),
            breadcrumbs: Vec::new(),
        };
    }
    PageInfo::default()
}

/// Port 1:1 dari `src/shared/components/Header.vue`.
///
/// Props untuk koordinator:
/// - `on_menu_click: Option<Callback<()>>` — dipanggil dari tombol menu
///   mobile (sama seperti prop `onMenuClick` Vue).
/// - `show_menu_button: bool` (default `true`) — tampil/sembunyi tombol menu.
/// - Judul/breadcrumb/filter/search dibaca dari `use_location()` + state
///   lokal inert; belum ada store Pinia padanannya.
#[component]
pub fn Header(
    #[prop(optional, into)] on_menu_click: Option<Callback<()>>,
    #[prop(optional, default = true)] show_menu_button: bool,
) -> impl IntoView {
    let location = use_location();
    let pathname = location.pathname;

    let page_info = Memo::new(move |_| get_page_info(&pathname.get()));

    // ponytail: display_name/login_method dari GET /api/auth/status nyata; gagal -> tetap kosong.
    let display_name = RwSignal::new(String::new());
    let login_method = RwSignal::new(String::new());
    // ponytail: salinan view (Copy) agar tangkapan spawn tidak merusak Fn pada <Show>.
    let (v_display_name, v_login_method) = (display_name, login_method);

    let status_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if status_fired.get_untracked() {
            return;
        }
        status_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/auth/status").await {
                display_name.set(v["displayName"].as_str().unwrap_or("").to_string());
                login_method.set(v["loginMethod"].as_str().unwrap_or("").to_string());
            }
        });
    });

    // ponytail: logout POST /api/auth/logout nyata lalu navigasi /login apa pun hasilnya.
    let navigate = StoredValue::new(use_navigate());
    let logging_out = RwSignal::new(false);
    let handle_logout = Callback::new(move |_| {
        if logging_out.get_untracked() {
            return;
        }
        logging_out.set(true);
        let navigate = navigate.get_value();
        leptos::task::spawn_local(async move {
            let _ = crate::api::post_json("/api/auth/logout", &json!({})).await;
            logging_out.set(false);
            let _ = navigate("/login", Default::default());
        });
    });

    let (donate_open, set_donate_open) = signal(false);
    let (changelog_open, set_changelog_open) = signal(false);

    // ponytail: headerFilter/headerSearch asal dari Pinia store — di slice statis hanya signal lokal, filter/search selalu tersembunyi (visible=false).
    let filter_visible = false;
    const FILTER_OPTIONS: &[(&str, &str)] = &[];
    let (filter_value, set_filter_value) = signal(String::new());
    let search_visible = false;
    let (search_query, set_search_query) = signal(String::new());
    let search_placeholder = "";

    let on_menu = Callback::new(move |_| {
        if let Some(cb) = on_menu_click {
            cb.run(());
        }
    });

    view! {
        <header class="shrink-0 flex items-center justify-between gap-3 px-4 lg:px-6 py-2 z-20">
            <div class="flex items-center gap-3 lg:hidden shrink-0">
                <Show when=move || show_menu_button>
                    <button
                        type="button"
                        class="p-2 -ml-2 rounded-full text-text-main hover:text-primary hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
                        aria-label="Open navigation"
                        on:click=move |_| on_menu.run(())
                    >
                        <span class="material-symbols-outlined">menu</span>
                    </button>
                </Show>
            </div>

            <div class="flex flex-col min-w-0 flex-1">
                <Show when=move || !page_info.get().breadcrumbs.is_empty()>
                    <div class="flex items-center gap-1.5 sm:gap-2 min-w-0">
                        {move || {
                            let crumbs = page_info.get().breadcrumbs;
                            let total = crumbs.len();
                            crumbs
                                .into_iter()
                                .enumerate()
                                .map(|(index, crumb)| {
                                    let is_last = index + 1 == total;
                                    let href = crumb.href.clone();
                                    let image = crumb.image.clone();
                                    let label = crumb.label.clone();
                                    view! {
                                        <div
                                            class=if is_last {
                                                "items-center gap-1.5 sm:gap-2 min-w-0 flex flex-1"
                                            } else {
                                                "items-center gap-1.5 sm:gap-2 min-w-0 hidden sm:flex shrink-0"
                                            }
                                        >
                                            {if index > 0 {
                                                view! {
                                                    <span class="material-symbols-outlined text-text-muted text-base hidden sm:inline">
                                                        chevron_right
                                                    </span>
                                                }
                                                .into_any()
                                            } else {
                                                view! { <></> }.into_any()
                                            }}
                                            {match href {
                                                Some(href) => view! {
                                                    <A
                                                        href=href
                                                        attr:class="text-text-muted hover:text-primary transition-colors truncate"
                                                    >
                                                        {label.clone()}
                                                    </A>
                                                }
                                                .into_any(),
                                                None => view! {
                                                    <div class="flex items-center gap-1.5 sm:gap-2 min-w-0">
                                                        {image.map(|src| {
                                                            view! {
                                                                <PreviewProviderIcon
                                                                    src=src
                                                                    alt=label.clone()
                                                                    size=28
                                                                    fallback_text={
                                                                        label.chars().take(2).collect::<String>().to_uppercase()
                                                                    }
                                                                    class_name="object-contain rounded max-w-[24px] max-h-[24px] sm:max-w-[28px] sm:max-h-[28px] shrink-0"
                                                                />
                                                            }
                                                        })}
                                                        <h1 class="text-base lg:text-2xl font-semibold text-text-main tracking-tight truncate">
                                                            {translate(&label)}
                                                        </h1>
                                                    </div>
                                                }
                                                .into_any(),
                                            }}
                                        </div>
                                    }
                                })
                                .collect_view()
                        }}
                    </div>
                </Show>
                <Show when=move || {
                    let info = page_info.get();
                    info.breadcrumbs.is_empty() && !info.title.is_empty()
                }>
                    <div>
                        <div class="flex items-center gap-2">
                            {move || {
                                page_info
                                    .get()
                                    .icon
                                    .map(|icon| {
                                        view! {
                                            <span class="material-symbols-outlined text-primary text-xl lg:text-2xl">{icon}</span>
                                        }
                                    })
                            }}
                            <h1 class="text-base lg:text-2xl font-semibold tracking-tight truncate">
                                {move || translate(&page_info.get().title).to_string()}
                            </h1>
                        </div>
                        <Show when=move || !page_info.with(|info| info.description.is_empty())>
                            <p class="hidden lg:block text-sm text-text-muted truncate">
                                {move || translate(&page_info.get().description).to_string()}
                            </p>
                        </Show>
                    </div>
                </Show>
            </div>

            <div class="flex items-center gap-1.5 shrink-0">
                <Show when=move || {
                    !v_display_name.get().is_empty()
                        && (v_login_method.get() == "OIDC" || v_login_method.get() == "SAML")
                }>
                    <div
                        class="hidden sm:flex h-9 items-center max-w-[220px] px-3 rounded-full lg-inset text-xs text-text-muted truncate"
                        title=move || v_display_name.get()
                    >
                        <span aria-hidden="true" class="material-symbols-outlined mr-1.5 text-primary" style="font-size: 14px">
                            person
                        </span>
                        <span class="truncate">{move || v_display_name.get()}</span>
                        <span class="ml-2 shrink-0 rounded-full bg-primary/10 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-primary">
                            {move || v_login_method.get()}
                        </span>
                    </div>
                </Show>

                <Show when=move || filter_visible>
                    <div class="relative w-[120px] sm:w-[140px]">
                        <select
                            aria-label="Filter"
                            class="w-full h-9 pl-3 rounded-full lg-inset appearance-none text-sm text-text-main cursor-pointer focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all"
                            on:change=move |ev| set_filter_value.set(leptos::tachys::dom::event_target_value(&ev))
                        >
                            {FILTER_OPTIONS
                                .iter()
                                .map(|(value, label)| {
                                    view! {
                                        <option value=*value selected=move || filter_value.get() == *value>
                                            {*label}
                                        </option>
                                    }
                                })
                                .collect_view()}
                        </select>
                    </div>
                </Show>

                <Show when=move || search_visible>
                    <div class="relative w-[160px] sm:w-[220px]">
                        <span
                            class="material-symbols-outlined absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none"
                            style="font-size: 18px"
                        >
                            search
                        </span>
                        <input
                            type="text"
                            prop:value=search_query
                            placeholder=search_placeholder
                            aria-label="Search"
                            class="w-full h-9 pl-8 pr-8 rounded-full lg-inset text-sm text-text-main placeholder:text-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all"
                            on:input=move |ev| set_search_query.set(leptos::tachys::dom::event_target_value(&ev))
                        />
                        <Show when=move || !search_query.get().is_empty()>
                            <button
                                type="button"
                                class="absolute right-1 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-main p-0.5 rounded"
                                aria-label="Clear search"
                                on:click=move |_| set_search_query.set(String::new())
                            >
                                <span class="material-symbols-outlined" style="font-size: 16px">
                                    close
                                </span>
                            </button>
                        </Show>
                    </div>
                </Show>

                <button
                    type="button"
                    class="hidden sm:flex h-9 items-center gap-1.5 px-3.5 rounded-full lg-inset text-sm font-medium text-text-muted transition-colors hover:text-text-main"
                    aria-label="Donate"
                    on:click=move |_| set_donate_open.set(true)
                >
                    <span aria-hidden="true" class="material-symbols-outlined text-brand-500" style="font-size: 18px">
                        volunteer_activism
                    </span>
                    <span class="hidden sm:inline">"Donate"</span>
                </button>

                <div class="flex h-9 items-center gap-0.5 rounded-full lg-inset p-0.5">
                    <PreviewThemeToggle />
                    <PreviewHeaderLanguage />
                    <PreviewHeaderMenu
                        on_logout=handle_logout
                        on_changelog=Callback::new(move |_| set_changelog_open.set(true))
                    />
                </div>
            </div>

            <PreviewDonateModal is_open=donate_open on_close=Callback::new(move |_| set_donate_open.set(false)) />
            <PreviewInfoModal
                is_open=changelog_open
                title="Change Log"
                on_close=Callback::new(move |_| set_changelog_open.set(false))
            />
        </header>
    }
}

/// Stub lokal `ProviderIcon.vue` (img + fallback 2 huruf), inert.
///
/// ponytail: komponen shared `ProviderIcon` belum terport di scope tugas
/// ini — stub ini meniru fallback asal dan memakai `<img>` biasa; ganti
/// dengan komponen shared sungguhan saat terport.
#[component]
pub fn PreviewProviderIcon(
    #[prop(optional, into)] src: Option<String>,
    #[prop(optional, into)] alt: Option<String>,
    #[prop(optional)] size: u32,
    #[prop(optional, into)] class_name: Option<String>,
    #[prop(optional, into)] fallback_text: Option<String>,
    #[prop(optional, into)] fallback_color: Option<String>,
) -> impl IntoView {
    let (errored, set_errored) = signal(false);
    let size = if size == 0 { 32 } else { size };
    let fallback_text = fallback_text.unwrap_or_else(|| "?".to_string());
    let fallback_class = format!(
        "inline-flex items-center justify-center font-bold rounded-lg {}",
        class_name.clone().unwrap_or_default()
    );
    let fallback_style = {
        let color = fallback_color
            .clone()
            .map(|c| format!("color: {};", c))
            .unwrap_or_default();
        format!(
            "width: {}px; height: {}px; font-size: {}px; {}",
            size,
            size,
            (size * 38 / 100).max(10),
            color
        )
    };
    let src_for_view = src.clone();
    let alt_for_view = alt.clone().unwrap_or_default();
    let class_for_view = class_name.clone().unwrap_or_default();
    let fallback_text_for_view = fallback_text.clone();
    let fallback_class_for_view = fallback_class.clone();
    move || {
        if src_for_view.is_none() || errored.get() {
            view! {
                <span class=fallback_class_for_view.clone() style=fallback_style.clone()>
                    {fallback_text_for_view.clone()}
                </span>
            }
            .into_any()
        } else {
            view! {
                <img
                    src=src_for_view.clone().unwrap_or_default()
                    alt=alt_for_view.clone()
                    width=size
                    height=size
                    class=class_for_view.clone()
                    loading="lazy"
                    decoding="async"
                    on:error=move |_| set_errored.set(true)
                />
            }
            .into_any()
        }
    }
}

/// Stub lokal `HeaderLanguage.vue`, inert.
///
/// ponytail: pilihan bahasa hanya state lokal (getPreferredLocale hanya baca preferensi lokal); tanpa panggilan jaringan. Switcher bahasa penuh belum terport.
#[component]
pub fn PreviewHeaderLanguage() -> impl IntoView {
    let (open, set_open) = signal(false);
    view! {
        <button
            type="button"
            class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
            title="Language"
            aria-label="Change language"
            aria-haspopup="dialog"
            aria-expanded=move || if open.get() { "true" } else { "false" }
            data-i18n-skip="true"
            on:click=move |_| set_open.set(true)
        >
            <span class="text-lg leading-none">"🇺🇸"</span>
        </button>
        <Show when=move || open.get()>
            // ponytail: LanguageSwitcher belum terport — klik tombol hanya membuka state lokal; tutup dengan klik di luar tidak disediakan di slice statis.
            <div class="fixed inset-0 z-50" on:click=move |_| set_open.set(false) />
        </Show>
    }
}

/// Stub lokal `HeaderMenu.vue` (grid_view → Change Log / Shutdown / Logout), inert.
///
/// ponytail: shutdown kini memanggil POST /api/version/shutdown nyata; tanpa toast sukses palsu. Fokus keyboard (arrow/Home/End) dan close-on-outside asal belum diport — menu tertutup saat item diklik atau tombol trigger diklik lagi.
#[component]
pub fn PreviewHeaderMenu(
    #[prop(optional, into)] on_logout: Option<Callback<()>>,
    #[prop(optional, into)] on_changelog: Option<Callback<()>>,
) -> impl IntoView {
    let (is_open, set_is_open) = signal(false);
    let (shutdown_open, set_shutdown_open) = signal(false);
    let (is_shutting_down, set_is_shutting_down) = signal(false);

    let close = Callback::new(move |_| set_is_open.set(false));
    let handle_shutdown = Callback::new(move |_| {
        if is_shutting_down.get_untracked() {
            return;
        }
        set_is_shutting_down.set(true);
        leptos::task::spawn_local(async move {
            let _ = crate::api::post_json("/api/version/shutdown", &json!({})).await;
            set_is_shutting_down.set(false);
            set_shutdown_open.set(false);
        });
    });
    let handle_logout = Callback::new(move |_| {
        set_is_open.set(false);
        if let Some(cb) = on_logout {
            cb.run(());
        }
    });

    let item_class = |danger: bool| {
        if danger {
            "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-red-700 dark:text-red-400 hover:bg-red-500/10"
        } else {
            "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-text-main hover:bg-white/50 dark:hover:bg-white/8"
        }
    };

    view! {
        <div class="relative">
            <button
                type="button"
                class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
                title="Menu"
                aria-label=move || if is_open.get() { "Close menu" } else { "Open menu" }
                aria-haspopup="menu"
                aria-expanded=move || if is_open.get() { "true" } else { "false" }
                aria-controls="app-menu"
                on:click=move |_| set_is_open.update(|open| *open = !*open)
            >
                <span aria-hidden="true" class="material-symbols-outlined" style="font-size: 18px">
                    grid_view
                </span>
            </button>

            <Show when=move || is_open.get()>
                <div
                    id="app-menu"
                    class="absolute right-0 top-full mt-2 w-60 lg-menu rounded-[16px] z-50 lg-materialize origin-top-right overflow-hidden p-1.5"
                    role="menu"
                    aria-label="App menu"
                >
                    <button
                        type="button"
                        role="menuitem"
                        class=item_class(false)
                        on:click=move |_| {
                            set_is_open.set(false);
                            if let Some(cb) = on_changelog {
                                cb.run(());
                            }
                        }
                    >
                        <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">
                            history
                        </span>
                        <span class="flex-1 text-left">"Change Log"</span>
                    </button>

                    <div role="separator" class="my-1 h-px bg-border-subtle" />

                    <button
                        type="button"
                        role="menuitem"
                        class=item_class(true)
                        on:click=move |_| {
                            set_is_open.set(false);
                            set_shutdown_open.set(true);
                        }
                    >
                        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">
                            power_settings_new
                        </span>
                        <span class="flex-1 text-left">"Shutdown"</span>
                    </button>

                    <button
                        type="button"
                        role="menuitem"
                        class=item_class(true)
                        on:click=move |_| handle_logout.run(())
                    >
                        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">
                            logout
                        </span>
                        <span class="flex-1 text-left">"Logout"</span>
                    </button>
                </div>
            </Show>

            <crate::layout::sidebar::PreviewConfirmModal
                is_open=shutdown_open
                title="Close Proxy"
                message="Are you sure you want to close the proxy server?"
                confirm_text="Close"
                cancel_text="Cancel"
                variant="danger"
                loading=is_shutting_down.get_untracked()
                on_close=close
                on_confirm=Callback::new(move |ev: leptos::ev::MouseEvent| {
                    let _ = ev;
                    handle_shutdown.run(());
                })
            />
        </div>
    }
}

/// Stub lokal `DonateModal.vue` (Support 9Router), inert.
///
/// ponytail: konten donasi hanya dari props bila pemakai menyediakannya; tidak ada pemuatan jaringan. Di header statis channels kosong, jadi badan modal kosong seperti keadaan belum termuat asal.
#[component]
pub fn PreviewDonateModal(
    #[prop(into)] is_open: ReadSignal<bool>,
    #[prop(optional, into)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    view! {
        <Show when=move || is_open.get()>
            <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                <div
                    class="absolute inset-0 lg-scrim"
                    aria-hidden="true"
                    on:click=move |_| {
                        if let Some(cb) = on_close {
                            cb.run(());
                        }
                    }
                />
                <div
                    role="dialog"
                    aria-modal="true"
                    aria-label="Support 9Router"
                    tabindex="-1"
                    class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]"
                >
                    <div class="flex items-center justify-between p-3 border-b border-border">
                        <h2 class="text-lg font-semibold text-text-main flex items-center gap-2">
                            <span class="material-symbols-outlined text-pink-500">volunteer_activism</span>
                            "Support 9Router"
                        </h2>
                        <button
                            type="button"
                            aria-label="Close"
                            class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
                            on:click=move |_| {
                                if let Some(cb) = on_close {
                                    cb.run(());
                                }
                            }
                        >
                            <span class="material-symbols-outlined text-[20px]">close</span>
                        </button>
                    </div>
                    <div class="p-6 overflow-y-auto flex-1"></div>
                </div>
            </div>
        </Show>
    }
}

/// Stub lokal `ChangelogModal.vue` (Change Log), inert.
///
/// ponytail: isi HTML hanya dari prop `html`; tanpa prop tampilkan badan kosong (keadaan belum termuat asal), tidak ada pemanggilan jaringan.
#[component]
pub fn PreviewInfoModal(
    #[prop(into)] is_open: ReadSignal<bool>,
    #[prop(into)] title: String,
    #[prop(optional, into)] html: Option<String>,
    #[prop(optional, into)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    view! {
        <Show when=move || is_open.get()>
            <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                <div
                    class="absolute inset-0 lg-scrim"
                    aria-hidden="true"
                    on:click=move |_| {
                        if let Some(cb) = on_close {
                            cb.run(());
                        }
                    }
                />
                <div
                    role="dialog"
                    aria-modal="true"
                    aria-label=title.clone()
                    tabindex="-1"
                    class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]"
                >
                    <div class="flex items-center justify-between p-3 border-b border-border">
                        <h2 class="text-lg font-semibold text-text-main">Change Log</h2>
                        <button
                            type="button"
                            aria-label="Close"
                            class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
                            on:click=move |_| {
                                if let Some(cb) = on_close {
                                    cb.run(());
                                }
                            }
                        >
                            <span class="material-symbols-outlined text-[20px]">close</span>
                        </button>
                    </div>
                    <div class="p-6 overflow-y-auto flex-1">
                        {html.clone().filter(|h| !h.is_empty()).map(|h| {
                            view! { <div class="changelog-body text-text-main">{h}</div> }
                        })}
                    </div>
                </div>
            </div>
        </Show>
    }
}

// Keep PreviewButton reachable for the menu stub parity (variant primary used by asal Update flow).
#[allow(dead_code)]
fn _preview_button_parity() -> impl IntoView {
    view! { <PreviewButton variant="primary">"x"</PreviewButton> }
}
