// ponytail: port 1:1 dari src/shared/components/HeaderMenu.vue, HeaderLanguage.vue, LanguageSwitcher.vue, NineRemoteButton.vue, dan NineRemotePromoModal.vue. Shutdown asal fetch /api/version/shutdown -> no-op lokal (ConfirmModal dipertahankan, tanpa jaringan); pilihan bahasa hanya state lokal/emit (getPreferredLocale hanya baca preferensi lokal, tanpa panggilan jaringan dan tanpa ganti documentElement.lang); CTA Get 9Remote asal membuka https://9remote.cc -> disabled/no-op berponytail (tanpa navigasi browser). Fokus keyboard (arrow/Home/End) dan close-on-outside asal belum diport — menu tertutup saat item diklik atau tombol trigger diklik lagi; Escape/backdrop-focus-trap dari Modal L1 mengikuti batas L1.
use leptos::prelude::*;
use leptos::tachys::dom::document;

use super::confirm_modal::ConfirmModal;
use super::modal::{Modal, ModalSize};

// ---------------------------------------------------------------------------
// Language data (dipakai HeaderLanguage + LanguageSwitcher)
// ---------------------------------------------------------------------------

/// Locale yang didukung (setara `LOCALES` di src/i18n/config.js).
pub const LOCALES: &[&str] = &[
    "en", "vi", "zh-CN", "zh-TW", "ja", "pt-BR", "pt-PT", "ko", "es", "de", "fr", "he", "ar", "ru",
    "pl", "cs", "nl", "tr", "uk", "tl", "id", "th", "km", "hi", "bn", "ur", "ro", "sv", "it", "el",
    "hu", "fi", "da", "no", "fa",
];

const DEFAULT_LOCALE: &str = "en";

/// Info tampilan satu locale (setara `getLocaleInfo` Vue).
pub struct LocaleInfo {
    pub name: &'static str,
    pub flag: &'static str,
}

pub fn locale_info(locale: &str) -> LocaleInfo {
    match locale {
        "en" => LocaleInfo {
            name: "English",
            flag: "🇺🇸",
        },
        "vi" => LocaleInfo {
            name: "Tiếng Việt",
            flag: "🇻🇳",
        },
        "zh-CN" => LocaleInfo {
            name: "简体中文",
            flag: "🇨🇳",
        },
        "zh-TW" => LocaleInfo {
            name: "繁體中文",
            flag: "🇹🇼",
        },
        "ja" => LocaleInfo {
            name: "日本語",
            flag: "🇯🇵",
        },
        "pt-BR" => LocaleInfo {
            name: "Português (Brasil)",
            flag: "🇧🇷",
        },
        "pt-PT" => LocaleInfo {
            name: "Português (Portugal)",
            flag: "🇵🇹",
        },
        "ko" => LocaleInfo {
            name: "한국어",
            flag: "🇰🇷",
        },
        "es" => LocaleInfo {
            name: "Español",
            flag: "🇪🇸",
        },
        "de" => LocaleInfo {
            name: "Deutsch",
            flag: "🇩🇪",
        },
        "fr" => LocaleInfo {
            name: "Français",
            flag: "🇫🇷",
        },
        "he" => LocaleInfo {
            name: "עברית",
            flag: "🇮🇱",
        },
        "ar" => LocaleInfo {
            name: "العربية",
            flag: "🇸🇦",
        },
        "ru" => LocaleInfo {
            name: "Русский",
            flag: "🇷🇺",
        },
        "pl" => LocaleInfo {
            name: "Polski",
            flag: "🇵🇱",
        },
        "cs" => LocaleInfo {
            name: "Čeština",
            flag: "🇨🇿",
        },
        "nl" => LocaleInfo {
            name: "Nederlands",
            flag: "🇳🇱",
        },
        "tr" => LocaleInfo {
            name: "Türkçe",
            flag: "🇹🇷",
        },
        "uk" => LocaleInfo {
            name: "Українська",
            flag: "🇺🇦",
        },
        "tl" => LocaleInfo {
            name: "Tagalog",
            flag: "🇵🇭",
        },
        "id" => LocaleInfo {
            name: "Indonesia",
            flag: "🇮🇩",
        },
        "th" => LocaleInfo {
            name: "ไทย",
            flag: "🇹🇭",
        },
        "km" => LocaleInfo {
            name: "ខ្មែរ",
            flag: "🇰🇭",
        },
        "hi" => LocaleInfo {
            name: "हिन्दी",
            flag: "🇮🇳",
        },
        "bn" => LocaleInfo {
            name: "বাংলা",
            flag: "🇧🇩",
        },
        "ur" => LocaleInfo {
            name: "اردو",
            flag: "🇵🇰",
        },
        "ro" => LocaleInfo {
            name: "Română",
            flag: "🇷🇴",
        },
        "sv" => LocaleInfo {
            name: "Svenska",
            flag: "🇸🇪",
        },
        "it" => LocaleInfo {
            name: "Italiano",
            flag: "🇮🇹",
        },
        "el" => LocaleInfo {
            name: "Ελληνικά",
            flag: "🇬🇷",
        },
        "hu" => LocaleInfo {
            name: "Magyar",
            flag: "🇭🇺",
        },
        "fi" => LocaleInfo {
            name: "Suomi",
            flag: "🇫🇮",
        },
        "da" => LocaleInfo {
            name: "Dansk",
            flag: "🇩🇰",
        },
        "no" => LocaleInfo {
            name: "Norsk",
            flag: "🇳🇴",
        },
        "fa" => LocaleInfo {
            name: "فارسی",
            flag: "🇮🇷",
        },
        _ => LocaleInfo {
            name: Box::leak(locale.to_string().into_boxed_str()),
            flag: "🌐",
        },
    }
}

fn is_supported_locale(locale: &str) -> bool {
    LOCALES.contains(&locale)
}

/// ponytail: getPreferredLocale asal membaca localStorage/cookie lokal — di sini hanya membaca preferensi lokal yang sama, tanpa panggilan jaringan; kegagalan storage jatuh ke default "en".
fn get_preferred_locale() -> String {
    if let Some(stored) = read_local_pref("9router.locale") {
        if is_supported_locale(&stored) {
            return stored;
        }
    }
    if let Some(cookie) = read_cookie("locale") {
        let normalized = normalize_locale(&cookie);
        if is_supported_locale(&normalized) {
            return normalized;
        }
    }
    DEFAULT_LOCALE.to_string()
}

fn read_local_pref(key: &str) -> Option<String> {
    // ponytail: web_sys Storage feature tidak aktif di crate ini (leptos::web_sys re-export tanpa feature Storage) — baca lewat js_sys Reflect agar tetap tanpa dependensi baru; ganti panggilan Storage langsung bila feature diaktifkan.
    let global = leptos::web_sys::window()?;
    let storage = leptos::web_sys::js_sys::Reflect::get(global.as_ref(), &leptos::web_sys::js_sys::JsString::from("localStorage").into()).ok()?;
    let value = leptos::web_sys::js_sys::Reflect::get(&storage, &leptos::web_sys::js_sys::JsString::from(key).into()).ok()?;
    value.as_string()
}

fn read_cookie(name: &str) -> Option<String> {
    // ponytail: web_sys Document::cookie feature tidak aktif — baca lewat js_sys Reflect; ganti panggilan langsung bila feature diaktifkan.
    let doc = document();
    let value = leptos::web_sys::js_sys::Reflect::get(doc.as_ref(), &leptos::web_sys::js_sys::JsString::from("cookie").into()).ok()?;
    let cookie = value.as_string()?;
    let prefix = format!("{name}=");
    cookie
        .split(';')
        .map(str::trim)
        .find_map(|part| part.strip_prefix(&prefix))
        .map(percent_decode)
}

/// ponytail: decodeURIComponent asal — decode %XX sederhana; kegagalan jatuh ke string mentah.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// ponytail: normalizeLocale asal (config.js) — hanya cabang yang dipakai getPreferredLocale untuk cookie.
fn normalize_locale(locale: &str) -> String {
    match locale {
        "zh" | "zh-CN" => "zh-CN".to_string(),
        "en" => "en".to_string(),
        "vi" => "vi".to_string(),
        _ => locale.to_string(),
    }
}

// ---------------------------------------------------------------------------
// HeaderMenu
// ---------------------------------------------------------------------------

fn menu_item_class(danger: bool) -> &'static str {
    if danger {
        "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-red-700 dark:text-red-400 hover:bg-red-500/10"
    } else {
        "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-text-main hover:bg-white/50 dark:hover:bg-white/8"
    }
}

/// Port HeaderMenu.vue: menu grid_view (Change Log / Shutdown / Logout).
///
/// Props: `on_logout` (setara prop `onLogout` + emit `logout` Vue),
/// `on_changelog` (pemicu slot changelog Vue; tanpa callback item Change Log
/// disabled/no-op), `changelog_label` (title disabled asal).
// ponytail: shutdown asal fetch POST /api/version/shutdown -> no-op lokal; ConfirmModal dipertahankan tanpa jaringan, tanpa toast sukses palsu.
#[component]
pub fn HeaderMenu(
    #[prop(optional)] on_logout: Option<Callback<()>>,
    #[prop(optional)] on_changelog: Option<Callback<()>>,
) -> impl IntoView {
    let (is_open, set_is_open) = signal(false);
    let (shutdown_open, set_shutdown_open) = signal(false);
    let (is_shutting_down, set_is_shutting_down) = signal(false);

    let close = move || set_is_open.set(false);
    let close_cb = Callback::new(move |_| set_is_open.set(false));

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
                on:click=move |_| set_is_open.update(|o| *o = !*o)
            >
                <span aria-hidden="true" class="material-symbols-outlined" style="font-size: 18px">"grid_view"</span>
            </button>

            {move || {
                is_open.get().then(|| {
                    let has_changelog = on_changelog.is_some();
                    view! {
                        <div
                            id="app-menu"
                            class="absolute right-0 top-full mt-2 w-60 lg-menu rounded-[16px] z-50 lg-materialize origin-top-right overflow-hidden p-1.5"
                            role="menu"
                            aria-label="App menu"
                        >
                            {if has_changelog {
                                view! {
                                    // ponytail: slot changelog Vue diganti callback `on_changelog`; tanpa callback item tetap disabled/no-op seperti Vue asal.
                                    <button
                                        type="button"
                                        role="menuitem"
                                        class=menu_item_class(false)
                                        on:click=move |_| {
                                            close();
                                            if let Some(cb) = on_changelog { cb.run(()); }
                                        }
                                    >
                                        <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">"history"</span>
                                        <span class="flex-1 text-left">"Change Log"</span>
                                    </button>
                                }
                                .into_any()
                            } else {
                                view! {
                                    <button
                                        type="button"
                                        role="menuitem"
                                        disabled=true
                                        aria-disabled="true"
                                        title="Change Log — ChangelogModal belum terport"
                                        class=format!("{} opacity-50 cursor-not-allowed", menu_item_class(false))
                                    >
                                        <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">"history"</span>
                                        <span class="flex-1 text-left">"Change Log"</span>
                                    </button>
                                }
                                .into_any()
                            }}

                            <div role="separator" class="my-1 h-px bg-border-subtle" />

                            <button
                                type="button"
                                role="menuitem"
                                class=menu_item_class(true)
                                on:click=move |_| {
                                    close();
                                    set_shutdown_open.set(true);
                                }
                            >
                                <span aria-hidden="true" class="material-symbols-outlined text-[18px]">"power_settings_new"</span>
                                <span class="flex-1 text-left">"Shutdown"</span>
                            </button>

                            <button
                                type="button"
                                role="menuitem"
                                class=menu_item_class(true)
                                on:click=move |_| {
                                    close();
                                    if let Some(cb) = on_logout { cb.run(()); }
                                }
                            >
                                <span aria-hidden="true" class="material-symbols-outlined text-[18px]">"logout"</span>
                                <span class="flex-1 text-left">"Logout"</span>
                            </button>
                        </div>
                    }
                })
            }}

            <ConfirmModal
                open=shutdown_open
                title="Close Proxy".to_string()
                message="Are you sure you want to close the proxy server?".to_string()
                confirm_text="Close".to_string()
                cancel_text="Cancel".to_string()
                variant="danger".to_string()
                loading=is_shutting_down.get_untracked()
                on_close=close_cb
                on_confirm=Callback::new(move |_| {
                    // ponytail: shutdown asal fetch POST /api/version/shutdown -> no-op lokal; ConfirmModal dipertahankan tanpa jaringan, tanpa toast sukses palsu.
                    set_is_shutting_down.set(false);
                    set_shutdown_open.set(false);
                })
            />
        </div>
    }
}

// ---------------------------------------------------------------------------
// LanguageSwitcher
// ---------------------------------------------------------------------------

/// Port LanguageSwitcher.vue: pemilih bahasa (trigger opsional + modal grid locale).
///
/// Controlled bila `open` diberikan (emit `on_close(locale)` saat tutup, seperti
/// `close(locale)` Vue); uncontrolled memakai signal internal dan melaporkan
/// `on_change(locale)` + `on_update_open(bool)`. Locale hanya state lokal/emit.
#[component]
pub fn LanguageSwitcher(
    /// Kelas pembungkus luar (setara `className` Vue).
    #[prop(optional, into)]
    class: Option<String>,
    /// Keadaan terbuka terkontrol. Absen = signal internal.
    #[prop(optional, into)]
    open: Option<Signal<bool>>,
    /// Sembunyikan tombol trigger (setara `hideTrigger` Vue).
    #[prop(default = false)]
    hide_trigger: bool,
    /// Locale terpilih awal (default: preferensi lokal).
    #[prop(optional, into)]
    locale: Option<String>,
    /// Pemilihan bahasa baru (setara emit `change` Vue).
    #[prop(optional)]
    on_change: Option<Callback<String>>,
    /// Tutup terkontrol dengan locale terpilih (setara emit `close` Vue).
    #[prop(optional)]
    on_close: Option<Callback<String>>,
    /// Perubahan keadaan terbuka tak terkontrol (setara emit `update:isOpen` Vue).
    #[prop(optional)]
    on_update_open: Option<Callback<bool>>,
) -> impl IntoView {
    let (internal_open, set_internal_open) = signal(false);
    let (current_locale, set_current_locale) = signal(locale.unwrap_or_else(get_preferred_locale));
    let controlled = open.is_some();
    let open_signal: Signal<bool> = open.unwrap_or_else(|| internal_open.into());

    let close_with_locale = {
        let on_close_cb = on_close;
        let on_update_cb = on_update_open;
        move |next: &str| {
            if controlled {
                if let Some(cb) = on_close_cb {
                    cb.run(next.to_string());
                }
            } else {
                set_internal_open.set(false);
                if let Some(cb) = on_update_cb {
                    cb.run(false);
                }
            }
        }
    };

    let handle_set_locale = {
        let on_change_cb = on_change;
        let close_with_locale = close_with_locale.clone();
        move |next: String| {
            if next == current_locale.get_untracked() {
                return;
            }
            set_current_locale.set(next.clone());
            if let Some(cb) = on_change_cb {
                cb.run(next.clone());
            }
            close_with_locale(&next);
        }
    };
    let handle_set_locale = std::sync::Arc::new(handle_set_locale);

    let trigger_click = {
        let on_update_cb = on_update_open;
        move |_| {
            let next = !open_signal.get_untracked();
            if !controlled {
                set_internal_open.set(next);
            }
            if let Some(cb) = on_update_cb {
                cb.run(next);
            }
            if next {
                set_current_locale.set(get_preferred_locale());
            }
        }
    };

    view! {
        <div class=class.unwrap_or_default()>
            {(!hide_trigger).then(|| {
                let handle = handle_set_locale.clone();
                let _ = handle;
                view! {
                    <button
                        type="button"
                        class="flex items-center gap-2 px-3 py-2 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
                        title="Language"
                        aria-label="Change language"
                        aria-haspopup="dialog"
                        aria-expanded=move || if open_signal.get() { "true" } else { "false" }
                        data-i18n-skip="true"
                        on:click=trigger_click
                    >
                        <span class="material-symbols-outlined text-[20px]">"language"</span>
                        <span class="text-sm font-medium">{move || locale_info(&current_locale.get()).name}</span>
                        <span class="text-lg">{move || locale_info(&current_locale.get()).flag}</span>
                    </button>
                }
            })}

            <Modal
                open=open_signal
                title="Select Language".to_string()
                size=ModalSize::Xl
                class="max-w-2xl flex flex-col max-h-[80vh]".to_string()
                on_close=Callback::new({
                    let close_with_locale = close_with_locale.clone();
                    move |_| close_with_locale(&current_locale.get_untracked())
                })
            >
                <div class="p-6 overflow-y-auto flex-1" data-i18n-skip="true">
                    <div class="grid grid-cols-[repeat(auto-fill,minmax(100px,1fr))] gap-2">
                        {LOCALES.iter().map(|item| {
                            let item = *item;
                            let info_name = locale_info(item).name;
                            let info_flag = locale_info(item).flag;
                            let handle = handle_set_locale.clone();
                            view! {
                                <button
                                    type="button"
                                    aria-pressed=move || current_locale.get() == item
                                    class=move || format!(
                                        "flex flex-col items-center justify-start gap-1 px-2 py-3 rounded-lg text-xs font-medium transition-colors w-full {}",
                                        if current_locale.get() == item { "bg-primary/15 text-primary ring-2 ring-primary" } else { "text-text-main hover:bg-black/5 dark:hover:bg-white/5" }
                                    )
                                    title=info_name
                                    on:click=move |_| handle(item.to_string())
                                >
                                    <span class="text-2xl">{info_flag}</span>
                                    <span class="text-center leading-tight line-clamp-2 h-8 flex items-center">{info_name}</span>
                                    {move || (current_locale.get() == item).then(|| view! {
                                        <span class="material-symbols-outlined text-sm">"check"</span>
                                    })}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </Modal>
        </div>
    }
}

// ---------------------------------------------------------------------------
// HeaderLanguage
// ---------------------------------------------------------------------------

/// Port HeaderLanguage.vue: tombol flag bahasa yang membuka LanguageSwitcher.
///
/// Locale hanya state lokal (getPreferredLocale hanya baca preferensi lokal);
/// tanpa panggilan jaringan. Locale awal dari `locale` opsional (default:
/// preferensi lokal); `on_change` opsional diteruskan ke switcher.
#[component]
pub fn HeaderLanguage(
    /// Locale awal tombol flag.
    #[prop(optional, into)]
    locale: Option<String>,
    /// Dipanggil saat bahasa berubah di switcher.
    #[prop(optional)]
    on_change: Option<Callback<String>>,
) -> impl IntoView {
    let (open, set_open) = signal(false);
    let (current, set_current) = signal(locale.unwrap_or_else(|| "en".to_string()));

    view! {
        <button
            type="button"
            class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
            title="Language"
            aria-label="Change language"
            aria-haspopup="dialog"
            aria-expanded=move || if open.get() { "true" } else { "false" }
            data-i18n-skip="true"
            on:click=move |_| {
                set_current.set(get_preferred_locale());
                set_open.set(true);
            }
        >
            <span class="text-lg leading-none">{move || {
                let code = current.get();
                if LOCALES.contains(&code.as_str()) { locale_info(&code).flag } else { "🌐" }
            }}</span>
        </button>

        <LanguageSwitcher
            hide_trigger=true
            open=open
            locale=current.get_untracked()
            on_change=on_change.unwrap_or_else(|| Callback::new(|_| {}))
            on_close=Callback::new(move |next: String| {
                set_open.set(false);
                set_current.set(next);
            })
        />
    }
}

// ---------------------------------------------------------------------------
// NineRemoteButton + NineRemotePromoModal
// ---------------------------------------------------------------------------

/// Port NineRemoteButton.vue: tombol Remote yang membuka modal promo 9Remote.
#[component]
pub fn NineRemoteButton() -> impl IntoView {
    let (is_open, set_is_open) = signal(false);
    view! {
        <button
            type="button"
            class="relative flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg transition-all text-text-muted hover:text-text-main hover:bg-black/5 dark:hover:bg-white/5"
            title="9Remote"
            on:click=move |_| set_is_open.set(true)
        >
            <span class="material-symbols-outlined text-[18px]">"computer"</span>
            <span class="text-xs font-medium">"Remote"</span>
        </button>

        <NineRemotePromoModal
            open=is_open
            on_close=Callback::new(move |_| set_is_open.set(false))
        />
    }
}

const NINE_FEATURES: &[(&str, &str, &str)] = &[
    ("terminal", "Terminal", "Full shell access"),
    ("cast", "Desktop", "Screen sharing"),
    ("folder_open", "Files", "Browse & edit files"),
];

const NINE_BULLETS: &[(&str, &str)] = &[
    ("qr_code_scanner", "Scan QR to connect instantly"),
    ("wifi_off", "No port forwarding needed"),
    ("devices", "Works on any device"),
];

/// Port NineRemotePromoModal.vue: modal promo 9Remote.
///
/// Props: `open` signal, `on_close`.
/// // ponytail: CTA asal membuka https://9remote.cc -> disabled/no-op (tanpa navigasi browser); URL hanya title tombol.
#[component]
pub fn NineRemotePromoModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    view! {
        <Modal
            open=open
            size=ModalSize::Sm
            class="max-w-sm overflow-hidden flex flex-col".to_string()
            show_traffic_lights=false
            on_close=Callback::new(move |_| {
                if let Some(cb) = on_close {
                    cb.run(());
                }
            })
        >
            <div class="flex w-full items-center justify-between px-5 py-3 border-b border-border-subtle">
                <div class="flex items-center gap-3">
                    <div class="w-7 h-7 rounded-[8px] flex items-center justify-center bg-[#e56a4a]">
                        <span class="material-symbols-outlined text-white text-base">"terminal"</span>
                    </div>
                    <span class="text-xs font-bold uppercase tracking-wider text-primary font-mono">"9Remote"</span>
                </div>
            </div>

            <div class="px-7 py-7 pb-9 flex flex-col gap-6">
                <div class="flex flex-col items-center gap-2 text-center mt-2">
                    <div class="w-14 h-14 rounded-[14px] flex items-center justify-center mb-1 bg-[#e56a4a] shadow-[var(--shadow-warm)]">
                        <span class="material-symbols-outlined text-white text-[30px]">"terminal"</span>
                    </div>
                    <h1 class="text-lg font-bold text-text-main tracking-tight">"9Remote"</h1>
                    <p class="text-xs text-text-muted leading-5 max-w-[220px]">"Access your terminal, desktop & files from anywhere"</p>
                </div>

                <div class="flex gap-2 w-full">
                    {NINE_FEATURES.iter().map(|(icon, label, desc)| view! {
                        <div class="flex-1 flex flex-col items-center gap-1.5 py-4 px-1 rounded-[10px] border border-border-subtle bg-surface-2">
                            <span class="material-symbols-outlined text-primary text-[22px]">{*icon}</span>
                            <p class="text-xs font-semibold text-text-main">{*label}</p>
                            <p class="text-[10px] text-text-muted text-center leading-4">{*desc}</p>
                        </div>
                    }).collect_view()}
                </div>

                <div class="flex flex-col gap-3 w-full">
                    {NINE_BULLETS.iter().map(|(icon, text)| view! {
                        <div class="flex items-center gap-2.5">
                            <span class="material-symbols-outlined flex-shrink-0 text-primary text-[16px]">{*icon}</span>
                            <span class="text-xs text-text-muted">{*text}</span>
                        </div>
                    }).collect_view()}
                </div>

                // ponytail: CTA asal membuka https://9remote.cc -> disabled/no-op (tanpa navigasi browser).
                <button
                    type="button"
                    disabled=true
                    aria-disabled="true"
                    title="https://9remote.cc"
                    class="w-full py-3 flex items-center justify-center gap-2 text-sm font-semibold text-white rounded-[10px] bg-[#e56a4a] hover:bg-[#c24a2f] active:scale-[0.98] transition-all disabled:opacity-50 disabled:cursor-not-allowed"
                >
                    <span class="material-symbols-outlined text-base">"open_in_new"</span>
                    "Get 9Remote"
                </button>
            </div>
        </Modal>
    }
}
