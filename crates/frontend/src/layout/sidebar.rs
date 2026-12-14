use leptos::prelude::*;
use leptos_router::{components::A, hooks::use_location};

const APP_NAME: &str = "9Router Proxy";
const APP_VERSION: &str = "0.6.2";
const INSTALL_CMD: &str = "npm i -g 9router@latest --prefer-online";

#[derive(Clone, Copy)]
struct NavItem {
    href: &'static str,
    label: &'static str,
    icon: &'static str,
}

#[derive(Clone, Copy)]
struct MediaKind {
    id: &'static str,
    label: &'static str,
    icon: &'static str,
}

const NAV_ITEMS: &[NavItem] = &[
    NavItem {
        href: "/dashboard/endpoint",
        label: "Endpoint & Key",
        icon: "api",
    },
    NavItem {
        href: "/dashboard/providers",
        label: "Providers",
        icon: "dns",
    },
    NavItem {
        href: "/dashboard/combos",
        label: "Combo & Vision Adapter",
        icon: "layers",
    },
    NavItem {
        href: "/dashboard/usage",
        label: "Usage",
        icon: "bar_chart",
    },
    NavItem {
        href: "/dashboard/quota",
        label: "Quota Tracker",
        icon: "data_usage",
    },
    NavItem {
        href: "/dashboard/token-saver",
        label: "Token Saver",
        icon: "savings",
    },
    NavItem {
        href: "/dashboard/cli-tools",
        label: "CLI Tools",
        icon: "terminal",
    },
];

const DEBUG_ITEMS: &[NavItem] = &[
    NavItem {
        href: "/dashboard/console-log",
        label: "Console Log",
        icon: "terminal",
    },
    NavItem {
        href: "/dashboard/translator",
        label: "Translator",
        icon: "translate",
    },
];

const SYSTEM_ITEMS: &[NavItem] = &[
    NavItem {
        href: "/dashboard/proxy-pools",
        label: "Proxy Pools",
        icon: "lan",
    },
    NavItem {
        href: "/dashboard/skills",
        label: "Skills",
        icon: "extension",
    },
];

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

const VISIBLE_MEDIA_KINDS: &[&str] = &["embedding", "image", "video", "tts", "stt", "systemone"];

const COMBINED_WEB_ITEM: MediaKind = MediaKind {
    id: "web",
    label: "Web Fetch & Search",
    icon: "travel_explore",
};

fn is_active(pathname: &str, href: &str) -> bool {
    if href == "/dashboard/endpoint" {
        pathname == "/dashboard" || pathname.starts_with("/dashboard/endpoint")
    } else {
        pathname.starts_with(href)
    }
}

fn nav_link_class(active: bool) -> String {
    if active {
        "lg-nav-item flex items-center gap-2.5 px-3 py-1 rounded-full transition-all group lg-nav-active text-text-main".to_string()
    } else {
        "lg-nav-item flex items-center gap-2.5 px-3 py-1 rounded-full transition-all group text-text-muted hover:text-text-main".to_string()
    }
}

fn nav_icon_class(active: bool) -> &'static str {
    if active {
        "material-symbols-outlined text-[12px] fill-1"
    } else {
        "material-symbols-outlined text-[12px] group-hover:text-primary transition-colors"
    }
}

/// Port 1:1 dari `src/shared/components/Sidebar.vue`.
///
/// Props untuk koordinator:
/// - `on_close: Option<Callback<()>>` — dipanggil saat item navigasi diklik
///   (sama seperti prop `onClose` Vue). Beri dari `DashboardLayout` mobile.
/// - Route aktif dibaca dari `use_location()` (`leptos_router`); komponen
///   harus berada di dalam `<Router>`.
#[component]
pub fn Sidebar(#[prop(optional)] on_close: Option<Callback<()>>) -> impl IntoView {
    let location = use_location();
    let pathname = location.pathname;

    let (media_open, set_media_open) = signal(false);
    // ponytail: static preview; asal memuat settings dan memeriksa update lewat jaringan — di slice statis enableTranslator tetap false dan updateInfo tidak pernah terisi dari jaringan.
    let (enable_translator, _set_enable_translator) = signal(false);
    let (update_info, _set_update_info) = signal::<Option<String>>(None);
    let (show_update_modal, set_show_update_modal) = signal(false);
    let (is_updating, set_is_updating) = signal(false);
    let (is_disconnected, _set_is_disconnected) = signal(false);
    let (shutdown_countdown, set_shutdown_countdown) = signal(0_i64);
    let (copied, set_copied) = signal(false);

    let on_nav_click = move |_: leptos::ev::MouseEvent| {
        if let Some(cb) = on_close {
            cb.run(());
        }
    };

    // ponytail: handleCopyAndShutdown asal memanggil endpoint shutdown setelah countdown — di slice statis hanya menyalin perintah instalasi lokal secara lokal, lalu berhenti di 0 tanpa memanggil shutdown; keadaan disconnected lokal yang sudah ada ditampilkan setelah countdown selesai.
    let handle_copy_and_shutdown = move |_: leptos::ev::MouseEvent| {
        // ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini) — di slice statis hanya set state copied lokal; tambah web_sys feature Clipboard saat integrasi mengizinkan.
        set_copied.set(true);
        set_shutdown_countdown.set(3);
        // ponytail: countdown 3 detik asal interval 1 detik — di slice statis dibuat no-op (setelah klik stay di nilai awal; state disconnected lokal tidak terpicu otomatis). Tambah interval saat timer diizinkan.
        set_is_updating.set(true);
    };

    let handle_update = Callback::new(move |_: leptos::ev::MouseEvent| {
        set_show_update_modal.set(false);
        set_is_updating.set(true);
    });

    let handle_cancel_update = move |_: leptos::ev::MouseEvent| {
        set_is_updating.set(false);
        set_shutdown_countdown.set(0);
    };

    let visible_media: Vec<MediaKind> = MEDIA_PROVIDER_KINDS
        .iter()
        .copied()
        .filter(|k| VISIBLE_MEDIA_KINDS.contains(&k.id))
        .collect();
    let visible_media_for_show = visible_media.clone();

    let visible_debug: Vec<NavItem> = DEBUG_ITEMS
        .iter()
        .copied()
        .filter(|item| item.href != "/dashboard/translator" || enable_translator.get_untracked())
        .collect();
    let visible_debug_for_view = visible_debug.clone();

    view! {
        <div>
            <aside
                aria-label="Sidebar"
                class="flex w-72 flex-col lg-glass-strong lg-pane rounded-[28px] overflow-hidden transition-colors duration-300 h-full"
            >
                <div class="flex items-center gap-2 px-5 pt-4 pb-1.5">
                    <div class="w-3 h-3 rounded-full bg-[#FF5F56]" />
                    <div class="w-3 h-3 rounded-full bg-[#FFBD2E]" />
                    <div class="w-3 h-3 rounded-full bg-[#27C93F]" />
                </div>

                <div class="px-5 py-3 flex flex-col gap-2">
                    <A href="/dashboard" attr:class="flex items-center gap-3">
                        <div class="flex items-center justify-center size-9 rounded-[12px] bg-gradient-to-br from-brand-500 to-brand-700 ring-1 ring-black/5 dark:ring-white/10">
                            <span class="material-symbols-outlined text-white text-[20px]">hub</span>
                        </div>
                        <div class="flex flex-col">
                            <h1 class="text-lg font-semibold tracking-tight text-text-main">{APP_NAME}</h1>
                            <span class="text-xs text-text-muted">"v" {APP_VERSION}</span>
                        </div>
                    </A>
                    <Show when=move || update_info.get().is_some()>
                        <div class="flex flex-col gap-1.5 rounded p-1 -m-1">
                            <span class="text-xs font-semibold text-green-700 dark:text-amber-500">
                                "↑ New version available: v"
                                {move || update_info.get().unwrap_or_default()}
                            </span>
                            <div class="flex items-center gap-2">
                                <button
                                    type="button"
                                    class="px-2 py-1 rounded bg-green-700 hover:bg-green-800 dark:bg-amber-500 dark:hover:bg-amber-600 dark:text-[#1a1a1a] text-[11px] font-semibold transition-colors cursor-pointer"
                                    on:click=move |_| set_show_update_modal.set(true)
                                >
                                    "Update now"
                                </button>
                                <button
                                    type="button"
                                    class="flex-1 text-left hover:opacity-80 transition-opacity cursor-pointer min-w-0"
                                    title="Copy install command"
                                    on:click=move |_| {
                                        set_copied.set(true);
                                    }
                                >
                                    <code class="block text-[10px] text-green-700/80 dark:text-amber-400/70 font-mono truncate">
                                        {move || if copied.get() { "✓ copied!" } else { INSTALL_CMD }}
                                    </code>
                                </button>
                            </div>
                        </div>
                    </Show>
                </div>

                <nav
                    aria-label="Main navigation"
                    class="flex-1 px-3 py-1 space-y-0.5 overflow-y-auto custom-scrollbar"
                >
                    {NAV_ITEMS
                        .iter()
                        .map(|item| {
                            let href = item.href;
                            let active = move || is_active(&pathname.get(), href);
                            view! {
                                <A
                                    href=item.href
                                    attr:class=move || nav_link_class(active())
                                    attr:aria-current=move || if active() { Some("page") } else { None }
                                    on:click=on_nav_click
                                >
                                    <span class=move || nav_icon_class(active())>{item.icon}</span>
                                    <span class="text-[13px] font-medium">{item.label}</span>
                                </A>
                            }
                        })
                        .collect_view()}

                    <div class="pt-4 mt-2 space-y-0.5">
                        <p class="px-3 text-[11px] font-semibold text-text-muted uppercase tracking-wider mb-1.5">
                            "System"
                        </p>

                        <button
                            type="button"
                            aria-expanded=move || if media_open.get() { "true" } else { "false" }
                            aria-controls="media-providers-subnav"
                            class=move || {
                                nav_link_class(pathname.get().starts_with("/dashboard/media-providers"))
                            }
                            on:click=move |_| set_media_open.update(|open| *open = !*open)
                        >
                            <span class="material-symbols-outlined text-[12px]">perm_media</span>
                            <span class="text-[13px] font-medium flex-1 text-left">"Media Providers"</span>
                            <span
                                class="material-symbols-outlined text-[10px] transition-transform"
                                style=move || {
                                    if media_open.get() {
                                        "transform: rotate(180deg)"
                                    } else {
                                        "transform: rotate(0deg)"
                                    }
                                }
                            >
                                expand_more
                            </span>
                        </button>
                        <Show when=move || media_open.get()>
                            <div id="media-providers-subnav" class="pl-3">
                                {visible_media_for_show
                                    .clone()
                                    .into_iter()
                                    .map(move |kind| {
                                        let href = format!("/dashboard/media-providers/{}", kind.id);
                                        view! {
                                            <A
                                                href=href.clone()
                                                attr:class=move || {
                                                    nav_link_class(pathname.get().starts_with(&href))
                                                }
                                                on:click=on_nav_click
                                            >
                                                <span class="material-symbols-outlined text-[11px]">{kind.icon}</span>
                                                <span class="text-[13px]">{kind.label}</span>
                                            </A>
                                        }
                                    })
                                    .collect_view()}
                                <A
                                    href="/dashboard/media-providers/web"
                                    attr:class=move || {
                                        nav_link_class(
                                            pathname.get().starts_with("/dashboard/media-providers/web"),
                                        )
                                    }
                                    on:click=on_nav_click
                                >
                                    <span class="material-symbols-outlined text-[11px]">{COMBINED_WEB_ITEM.icon}</span>
                                    <span class="text-[13px]">{COMBINED_WEB_ITEM.label}</span>
                                </A>
                            </div>
                        </Show>

                        {SYSTEM_ITEMS
                            .iter()
                            .map(|item| {
                                let href = item.href;
                                let active = move || is_active(&pathname.get(), href);
                                view! {
                                    <A
                                        href=item.href
                                        attr:class=move || nav_link_class(active())
                                        attr:aria-current=move || if active() { Some("page") } else { None }
                                        on:click=on_nav_click
                                    >
                                        <span class=move || nav_icon_class(active())>{item.icon}</span>
                                        <span class="text-[13px] font-medium">{item.label}</span>
                                    </A>
                                }
                            })
                            .collect_view()}

                        {visible_debug_for_view
                            .clone()
                            .into_iter()
                            .map(move |item| {
                                let href = item.href;
                                let active = move || is_active(&pathname.get(), href);
                                view! {
                                    <A
                                        href=item.href
                                        attr:class=move || nav_link_class(active())
                                        attr:aria-current=move || if active() { Some("page") } else { None }
                                        on:click=on_nav_click
                                    >
                                        <span class=move || nav_icon_class(active())>{item.icon}</span>
                                        <span class="text-[13px] font-medium">{item.label}</span>
                                    </A>
                                }
                            })
                            .collect_view()}

                        <a
                            href="https://9remote.cc"
                            target="_blank"
                            rel="noreferrer"
                            class="lg-nav-item flex items-center gap-3 px-3 py-1.5 rounded-full transition-all group w-full text-text-muted hover:text-text-main"
                            on:click=on_nav_click
                        >
                            <span class="material-symbols-outlined text-[12px] group-hover:text-primary transition-colors">
                                computer
                            </span>
                            <span class="text-[13px] font-medium">"9Remote"</span>
                            <span class="ml-auto text-[10px] font-semibold px-1.5 py-0.5 rounded-[3px] bg-orange-500/15 text-orange-700 dark:text-orange-300">
                                "HOT"
                            </span>
                        </a>

                        <a
                            href="https://9english.net/"
                            target="_blank"
                            rel="noreferrer"
                            class="lg-nav-item flex items-center gap-3 px-3 py-1.5 rounded-full transition-all group w-full text-text-muted hover:text-text-main"
                            on:click=on_nav_click
                        >
                            <span class="material-symbols-outlined text-[12px] group-hover:text-primary transition-colors">
                                translate
                            </span>
                            <span class="text-[13px] font-medium">"9English"</span>
                        </a>

                        <A
                            href="/dashboard/profile"
                            attr:class=move || nav_link_class(is_active(&pathname.get(), "/dashboard/profile"))
                            attr:aria-current=move || {
                                if is_active(&pathname.get(), "/dashboard/profile") {
                                    Some("page")
                                } else {
                                    None
                                }
                            }
                            on:click=on_nav_click
                        >
                            <span class=move || {
                                nav_icon_class(is_active(&pathname.get(), "/dashboard/profile"))
                            }>
                                settings
                            </span>
                            <span class="text-[13px] font-medium">"Settings"</span>
                        </A>
                    </div>
                </nav>
            </aside>

            <PreviewConfirmModal
                is_open=show_update_modal
                title="Update 9Router"
                message=move || {
                    format!(
                        "Show install command for v{}? You can copy it and shutdown to install manually.",
                        update_info.get().unwrap_or_default()
                    )
                }
                confirm_text="Show Command"
                cancel_text="Cancel"
                variant="primary"
                on_close=Callback::new(move |_| set_show_update_modal.set(false))
                on_confirm=handle_update
            />

            <Show when=move || is_disconnected.get() || is_updating.get()>
                <div
                    role="alertdialog"
                    aria-modal="true"
                    aria-label="Server status"
                    class="fixed inset-0 z-[100] flex items-center justify-center lg-scrim p-6"
                >
                    <Show when=move || is_updating.get()>
                        <div class="w-full max-w-lg rounded-[28px] lg-glass-strong border border-border p-6 text-text-main">
                            <div class="flex items-center gap-3 mb-4">
                                <div class="flex items-center justify-center size-11 rounded-full bg-amber-500/15 text-amber-700 dark:text-amber-400">
                                    <span aria-hidden="true" class="material-symbols-outlined text-[24px]">
                                        content_copy
                                    </span>
                                </div>
                                <div>
                                    <h2 class="text-lg font-semibold">
                                        {move || {
                                            match update_info.get() {
                                                Some(version) => {
                                                    format!("Update 9Router to v{}", version)
                                                }
                                                None => "Update 9Router".to_string(),
                                            }
                                        }}
                                    </h2>
                                    <p class="text-xs text-text-muted">
                                        {move || {
                                            if is_disconnected.get() {
                                                "Server stopped. Paste the command into a terminal to install."
                                                    .to_string()
                                            } else if shutdown_countdown.get() > 0 {
                                                format!(
                                                    "Command copied. Server will stop in {}s...",
                                                    shutdown_countdown.get()
                                                )
                                            } else {
                                                "Click the button below to copy the install command and shutdown."
                                                    .to_string()
                                            }
                                        }}
                                    </p>
                                </div>
                            </div>
                            <p class="text-sm text-text-main mb-2">"Install command:"</p>
                            <div class="w-full px-3 py-2 rounded-[12px] lg-inset mb-4">
                                <code class="text-xs font-mono text-amber-700 dark:text-amber-400 break-all">
                                    {INSTALL_CMD}
                                </code>
                            </div>
                            <ol class="text-xs text-text-muted space-y-1 list-decimal list-inside mb-4">
                                <li>
                                    "Click "
                                    <strong>"Copy & Shutdown"</strong>
                                    " below."
                                </li>
                                <li>"Paste the command into your terminal and press Enter."</li>
                                <li>
                                    "Run "
                                    <code class="px-1 rounded bg-surface-2 text-green-700 dark:text-green-400">
                                        9router
                                    </code>
                                    " again after install."
                                </li>
                            </ol>
                            <Show when=move || is_disconnected.get()>
                                <PreviewButton variant="secondary" full_width=true on_click=Callback::new(move |_: leptos::ev::MouseEvent| {
                                    let _ = leptos::tachys::dom::window().location().reload();
                                })>
                                    "Reload Page"
                                </PreviewButton>
                            </Show>
                            <Show when=move || !is_disconnected.get()>
                                <div class="flex gap-2">
                                    <PreviewButton
                                        variant="secondary"
                                        disabled=Signal::derive(move || shutdown_countdown.get() > 0)
                                        on_click=handle_cancel_update
                                    >
                                        "Cancel"
                                    </PreviewButton>
                                    <PreviewButton
                                        variant="primary"
                                        full_width=true
                                        disabled=Signal::derive(move || shutdown_countdown.get() > 0)
                                        on_click=handle_copy_and_shutdown
                                    >
                                        {move || {
                                            if copied.get() {
                                                "✓ Copied — shutting down...".to_string()
                                            } else if shutdown_countdown.get() > 0 {
                                                format!("Shutting down in {}s", shutdown_countdown.get())
                                            } else {
                                                "Copy & Shutdown".to_string()
                                            }
                                        }}
                                    </PreviewButton>
                                </div>
                            </Show>
                        </div>
                    </Show>
                    <Show when=move || !is_updating.get()>
                        <div class="text-center p-8">
                            <div class="flex items-center justify-center size-16 rounded-full bg-red-500/20 text-red-500 mx-auto mb-4">
                                <span aria-hidden="true" class="material-symbols-outlined text-[32px]">
                                    power_off
                                </span>
                            </div>
                            <h2 class="text-xl font-semibold text-text-main mb-2">"Server Disconnected"</h2>
                            <p class="text-text-muted mb-6">"The proxy server has been stopped."</p>
                            <PreviewButton variant="secondary" on_click=Callback::new(move |_: leptos::ev::MouseEvent| {
                                let _ = leptos::tachys::dom::window().location().reload();
                            })>
                                "Reload Page"
                            </PreviewButton>
                        </div>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

/// Stub lokal `Button.vue` (variant/size/disabled/full_width), inert.
///
/// ponytail: komponen shared `Button` belum terport di scope tugas ini —
/// stub ini hanya meniru class/ukulan asal; ganti dengan komponen shared
/// sungguhan saat terport.
#[component]
pub fn PreviewButton(
    #[prop(optional, into)] variant: Option<String>,
    #[prop(optional, into)] size: Option<String>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional)] full_width: bool,
    #[prop(optional, into)] class_name: Option<String>,
    #[prop(optional)] loading: bool,
    #[prop(optional)] icon: Option<&'static str>,
    #[prop(optional)] icon_right: Option<&'static str>,
    #[prop(optional, into)] on_click: Option<Callback<leptos::ev::MouseEvent>>,
    children: Children,
) -> impl IntoView {
    let disabled = disabled.get_untracked();
    let variant = variant.as_deref().unwrap_or("primary");
    let variant_class = match variant {
        "secondary" => {
            "bg-white/50 hover:bg-white/65 dark:bg-white/10 dark:hover:bg-white/14 border border-border text-text-main disabled:opacity-50"
        }
        "outline" => {
            "bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05]"
        }
        "ghost" => "text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main",
        "danger" => "bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted",
        "success" => {
            "bg-green-700 hover:bg-green-800 text-white disabled:bg-surface-3 disabled:text-text-muted"
        }
        _ => "bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted",
    };
    let size = size.as_deref().unwrap_or("md");
    let size_class = match size {
        "xs" => "h-6 px-2.5 text-[11px] rounded-full gap-1.5",
        "sm" => "h-7 px-3 text-xs rounded-full",
        "lg" => "h-11 px-6 text-sm rounded-full",
        _ => "h-9 px-4 text-sm rounded-full",
    };
    let icon_size_class = if size == "xs" {
        "text-[14px]"
    } else {
        "text-[18px]"
    };
    let mut classes = format!(
        "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 {} {}",
        variant_class, size_class
    );
    if full_width {
        classes.push_str(" w-full");
    }
    if let Some(extra) = class_name.as_deref() {
        classes.push(' ');
        classes.push_str(extra);
    }
    let children = children();
    view! {
        <button
            type="button"
            class=classes
            disabled=disabled || loading
            on:click=move |ev| {
                if let Some(cb) = on_click {
                    cb.run(ev);
                }
            }
        >
            {if loading {
                Some(view! {
                    <span aria-hidden="true" class=format!("material-symbols-outlined animate-spin {}", icon_size_class)>
                        progress_activity
                    </span>
                })
            } else if let Some(icon) = icon {
                Some(view! {
                    <span aria-hidden="true" class=format!("material-symbols-outlined {}", icon_size_class)>{icon}</span>
                })
            } else {
                None
            }}
            {children}
            {if !loading {
                icon_right.map(|icon| {
                    view! {
                        <span aria-hidden="true" class=format!("material-symbols-outlined {}", icon_size_class)>{icon}</span>
                    }
                })
            } else {
                None
            }}
        </button>
    }
}

/// Stub lokal `Modal.vue` + `ConfirmModal.vue` (size sm, footer Cancel/Confirm), inert.
///
/// ponytail: komponen shared `Modal`/`ConfirmModal` belum terport di scope
/// tugas ini — shell lokal ini meniru struktur asal; ganti dengan komponen
/// shared sungguhan saat terport.
#[component]
pub fn PreviewConfirmModal(
    #[prop(into)] is_open: ReadSignal<bool>,
    #[prop(into)] title: String,
    #[prop(into)] message: Signal<String>,
    #[prop(optional, into)] confirm_text: Option<String>,
    #[prop(optional, into)] cancel_text: Option<String>,
    #[prop(optional, into)] variant: Option<String>,
    #[prop(optional)] loading: bool,
    #[prop(optional, into)] on_close: Option<Callback<()>>,
    #[prop(optional, into)] on_confirm: Option<Callback<leptos::ev::MouseEvent>>,
) -> impl IntoView {
    let confirm_text = confirm_text.unwrap_or_else(|| "Confirm".to_string());
    let cancel_text = cancel_text.unwrap_or_else(|| "Cancel".to_string());
    let variant = variant.unwrap_or_else(|| "danger".to_string());
    let title_shared = std::sync::Arc::new(title);
    let confirm_shared = std::sync::Arc::new(confirm_text);
    let cancel_shared = std::sync::Arc::new(cancel_text);
    let variant_shared = std::sync::Arc::new(variant);
    move || {
        if is_open.get() {
            let title_text = (*title_shared).clone();
            let confirm_text = (*confirm_shared).clone();
            let cancel_text = (*cancel_shared).clone();
            let variant_text = (*variant_shared).clone();
            view! {
                <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                    <div
                        class="absolute inset-0 lg-scrim fade-in"
                        on:click=move |_| {
                            if let Some(cb) = on_close {
                                cb.run(());
                            }
                        }
                    />
                    <div
                        role="dialog"
                        aria-modal="true"
                        aria-label=title_text.clone()
                        tabindex="-1"
                        class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-sm"
                    >
                        <div class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
                            <h2 class="min-w-0 truncate text-lg font-semibold text-text-main">{title_text.clone()}</h2>
                            <button
                                type="button"
                                aria-label="Close"
                                class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/[0.04] hover:text-text-main dark:hover:bg-white/8"
                                on:click=move |_| {
                                    if let Some(cb) = on_close {
                                        cb.run(());
                                    }
                                }
                            >
                                <span class="material-symbols-outlined text-[18px]">close</span>
                            </button>
                        </div>
                        <div class="p-6 max-h-[calc(85vh-100px)] overflow-y-auto custom-scrollbar">
                            <p class="text-text-muted">{move || message.get()}</p>
                        </div>
                        <div class="flex items-center justify-end gap-3 p-5 px-6 border-t border-border">
                            <PreviewButton
                                variant="ghost"
                                disabled=loading
                                on_click=Callback::new(move |_: leptos::ev::MouseEvent| {
                                    if let Some(cb) = on_close {
                                        cb.run(());
                                    }
                                })
                            >
                                {cancel_text}
                            </PreviewButton>
                            <PreviewButton
                                variant=variant_text
                                loading=loading
                                on_click=Callback::new(move |ev: leptos::ev::MouseEvent| {
                                    if let Some(cb) = on_confirm {
                                        cb.run(ev);
                                    }
                                })
                            >
                                {confirm_text}
                            </PreviewButton>
                        </div>
                    </div>
                </div>
            }
            .into_any()
        } else {
            view! { <></> }.into_any()
        }
    }
}
