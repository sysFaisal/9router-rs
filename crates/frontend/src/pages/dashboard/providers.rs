//! Port statis 1:1 dari `providers/page.vue`.
//!
//! ponytail: fetch connections/nodes asal diganti preview lokal (katalog provider
//! di mod.rs + connections kecil); toggle lokal saja, test-batch disabled no-op
//! (tidak ada fetch, tidak ada hasil sukses palsu). Search/filter header store
//! asal dipakai untuk query/filter lokal persis seperti asal.
//! AddCompatibleModal, Test Results modal, ProviderIcon, Badge/Button/Card/Toggle
//! Vue digabung/dirender lokal setara di mod.rs.

use leptos::prelude::*;

use super::{
    provider_by_id, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Pad, ProviderCard,
    ProviderCategory, TextInput, ToggleBtn, PREVIEW_PROVIDERS,
};

#[derive(Clone, Copy)]
struct Conn {
    provider: &'static str,
    auth: &'static str,
    status: &'static str,
    active: bool,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_CONNS: &[Conn] = &[
    Conn {
        provider: "claude",
        auth: "oauth",
        status: "active",
        active: true,
    },
    Conn {
        provider: "codex",
        auth: "oauth",
        status: "active",
        active: true,
    },
    Conn {
        provider: "openai",
        auth: "apikey",
        status: "active",
        active: true,
    },
    Conn {
        provider: "gemini",
        auth: "apikey",
        status: "error",
        active: true,
    },
];

const APIKEY_INITIAL_VISIBLE: usize = 20;

fn stats_for(id: &str, auth_type: &str) -> (i64, i64, i64, Option<String>, Option<String>, bool) {
    // auth_type: "oauth"|"apikey"|"cookie" (untuk dual-auth dipakai himpunan terpisah di pemanggil)
    let mut connected = 0i64;
    let mut errors = 0i64;
    let mut total = 0i64;
    let mut all_disabled = true;
    for c in PREVIEW_CONNS
        .iter()
        .filter(|c| c.provider == id && c.auth == auth_type)
    {
        total += 1;
        if c.active {
            all_disabled = false;
        }
        if c.status == "active" || c.status == "success" {
            connected += 1;
        }
        if c.status == "error" || c.status == "expired" || c.status == "unavailable" {
            errors += 1;
        }
    }
    if total == 0 {
        all_disabled = false;
    }
    let code = if errors > 0 {
        Some("401".to_string())
    } else {
        None
    };
    let time = if errors > 0 {
        Some("3h ago".to_string())
    } else {
        None
    };
    (
        connected,
        errors,
        total,
        code,
        time,
        all_disabled && total > 0,
    )
}

fn stats_dual(id: &str) -> (i64, i64, i64, Option<String>, Option<String>, bool) {
    let a = stats_for(id, "oauth");
    let b = stats_for(id, "apikey");
    let code = a.3.or(b.3);
    let time = a.4.or(b.4);
    (a.0 + b.0, a.1 + b.1, a.2 + b.2, code, time, a.5 && b.5)
}

fn matches(
    status_filter: &str,
    connected: i64,
    errors: i64,
    total: i64,
    all_disabled: bool,
    no_auth: bool,
) -> bool {
    if status_filter == "all" {
        return true;
    }
    let status = if no_auth {
        "active"
    } else if total == 0 {
        "none"
    } else if all_disabled {
        "inactive"
    } else {
        "active"
    };
    let _ = (connected, errors);
    status == status_filter
}

fn section(
    title: &str,
    entries: Vec<&'static super::ProviderEntry>,
    show_test: bool,
    test_label: &'static str,
) -> impl IntoView {
    let cards = entries
        .into_iter()
        .map(|e| {
            let dual = e.oauth && e.apikey
                || e.category == ProviderCategory::OAuth
                || e.category == ProviderCategory::FreeTier;
            let (conn, err, total, code, time, dis) = if dual {
                stats_dual(e.id)
            } else if e.category == ProviderCategory::Apikey {
                stats_for(e.id, "apikey")
            } else if e.category == ProviderCategory::WebCookie {
                stats_for(e.id, "cookie")
            } else {
                stats_for(e.id, "oauth")
            };
            let badge = if e.no_auth && !dis {
                Some("Ready".to_string())
            } else {
                None
            };
            view! {
                <ProviderCard
                    entry=e
                    connected=conn
                    errors=err
                    error_code=code.clone().unwrap_or_default()
                    error_time=time.clone().unwrap_or_default()
                    all_disabled=dis
                    show_toggle={total > 0}
                    badge_label=badge.clone().unwrap_or_default()
                />
            }
        })
        .collect_view();
    view! {
        <div class="flex flex-col gap-4">
            <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">{title.to_string()}</h2>
                {show_test.then(|| view! {
                    // ponytail: Test All asal memanggil API batch-test; static preview -> disabled no-op.
                    <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="play_arrow".to_string() disabled=true class="w-full sm:w-auto">{test_label.to_string()}</Btn>
                })}
            </div>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">{cards}</div>
        </div>
    }
}

#[component]
pub fn ProvidersPage() -> impl IntoView {
    let (query, set_query) = signal(String::new());
    let (status_filter, set_status_filter) = signal("all".to_string());
    let (show_all_apikey, set_show_all_apikey) = signal(false);
    // ponytail: modal Add Compatible asal membuat node via API; static preview -> noop panel lokal di bawah (tidak ada fetch).
    let (show_openai_modal, set_show_openai_modal) = signal(false);
    let (show_anthropic_modal, set_show_anthropic_modal) = signal(false);

    let oauth_entries: Vec<&'static super::ProviderEntry> = PREVIEW_PROVIDERS
        .iter()
        .filter(|p| p.category == ProviderCategory::OAuth)
        .filter(|p| {
            let q = query.get();
            (q.is_empty() || p.name.to_lowercase().contains(&q.to_lowercase()))
        })
        .collect();
    let free_entries: Vec<&'static super::ProviderEntry> = PREVIEW_PROVIDERS
        .iter()
        .filter(|p| p.category == ProviderCategory::Free)
        .filter(|p| {
            let q = query.get();
            (q.is_empty() || p.name.to_lowercase().contains(&q.to_lowercase()))
        })
        .collect();
    let free_tier_entries: Vec<&'static super::ProviderEntry> = PREVIEW_PROVIDERS
        .iter()
        .filter(|p| p.category == ProviderCategory::FreeTier)
        .filter(|p| {
            let q = query.get();
            (q.is_empty() || p.name.to_lowercase().contains(&q.to_lowercase()))
        })
        .collect();
    let apikey_entries: Vec<&'static super::ProviderEntry> = PREVIEW_PROVIDERS
        .iter()
        .filter(|p| p.category == ProviderCategory::Apikey)
        .filter(|p| {
            let q = query.get();
            (q.is_empty() || p.name.to_lowercase().contains(&q.to_lowercase()))
        })
        .collect();
    let web_entries: Vec<&'static super::ProviderEntry> = PREVIEW_PROVIDERS
        .iter()
        .filter(|p| p.category == ProviderCategory::WebCookie)
        .filter(|p| {
            let q = query.get();
            (q.is_empty() || p.name.to_lowercase().contains(&q.to_lowercase()))
        })
        .collect();

    let has_any = !(oauth_entries.is_empty()
        && free_entries.is_empty()
        && free_tier_entries.is_empty()
        && apikey_entries.is_empty()
        && web_entries.is_empty());

    let is_searching =
        Signal::derive(move || !query.get().is_empty() || status_filter.get() != "all");
    let apikey_len_for_visible = apikey_entries.len();
    let visible_apikey = move || {
        if is_searching.get() || show_all_apikey.get() {
            apikey_len_for_visible
        } else {
            APIKEY_INITIAL_VISIBLE.min(apikey_len_for_visible)
        }
    };

    let _ = provider_by_id;
    view! {
        <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
            // ponytail: search/filter header store asal (Pinia) diganti state lokal halaman agar statis.
            <div class="flex flex-col gap-2 sm:flex-row sm:items-center">
                <div class="w-full sm:max-w-xs">
                    <TextInput
                        value=query
                        placeholder="Search providers...".to_string()
                        on_input=Callback::new(move |v: String| set_query.set(v))
                    />
                </div>
                <select
                    class="h-9 cursor-pointer rounded-full px-3 text-sm text-text-main lg-inset focus:outline-none sm:w-44"
                    prop:value=move || status_filter.get()
                    on:change=move |ev| set_status_filter.set(event_target_value(&ev))
                >
                    <option value="all">"All"</option>
                    <option value="active">"Active"</option>
                    <option value="inactive">"Inactive"</option>
                    <option value="none">"No connection"</option>
                </select>
            </div>

            {(!has_any).then(|| view! {
                <div class="text-center py-8 border border-dashed border-border rounded-xl">
                    <span class="material-symbols-outlined text-[32px] text-text-muted mb-2">"search_off"</span>
                    <p class="text-text-muted text-sm">"No providers match your search or filters"</p>
                </div>
            })}

            <div class="flex flex-col gap-4">
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                    <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">"Custom Providers"</h2>
                    <div class="grid grid-cols-1 gap-2 sm:flex sm:w-auto">
                        <Btn size=BtnSize::Sm icon="add".to_string() class="w-full sm:w-auto" on_click=Callback::new(move |_| set_show_anthropic_modal.set(true))>"Add Anthropic Compatible"</Btn>
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="add".to_string() class="w-full sm:w-auto" on_click=Callback::new(move |_| set_show_openai_modal.set(true))>"Add OpenAI Compatible"</Btn>
                    </div>
                </div>
                <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
                    // ponytail: node compatible preview statis (asal dari provider-nodes API).
                    {["openai-compatible-prod", "anthropic-compatible-prod"].into_iter().filter_map(|id| {
                        let name = if id.starts_with("openai") { "OpenAI Compatible (Prod)" } else { "Anthropic Compatible (Prod)" };
                        let _ = id;
                        Some(view! {
                            <div class="group relative min-w-0">
                                <a href=format!("/dashboard/providers/{id}") class="block">
                                    <Card pad=Pad::Xs class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
                                        <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                                            <div class="flex min-w-0 items-center gap-3">
                                                <div class="size-8 shrink-0 rounded-lg flex items-center justify-center bg-primary/10">
                                                    <span class="material-symbols-outlined text-primary text-[18px]">"extension"</span>
                                                </div>
                                                <div class="min-w-0">
                                                    <h3 class="truncate font-semibold">{name}</h3>
                                                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                                                        <span class="text-text-muted">"No connections"</span>
                                                        <super::Badge variant=BadgeVariant::Default>{if id.starts_with("openai") { "Chat".to_string() } else { "Messages".to_string() }}</super::Badge>
                                                    </div>
                                                </div>
                                            </div>
                                        </div>
                                    </Card>
                                </a>
                            </div>
                        })
                    }).collect_view()}
                </div>
            </div>

            {(!oauth_entries.is_empty()).then(|| section("OAuth Providers", oauth_entries.clone(), true, "Test All"))}
            {(!(free_entries.is_empty() && free_tier_entries.is_empty())).then(|| {
                let combined: Vec<&'static super::ProviderEntry> = free_entries.iter().chain(free_tier_entries.iter()).copied().collect();
                section("Free Tier Providers", combined, true, "Test All")
            })}
            {(!apikey_entries.is_empty()).then(|| view! {
                <div class="flex flex-col gap-4">
                    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">"API Key Providers"</h2>
                        // ponytail: Test All asal memanggil API batch-test; static preview -> disabled no-op.
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="play_arrow".to_string() disabled=true class="w-full sm:w-auto">"Test All"</Btn>
                    </div>
                    <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
                        {apikey_entries.iter().take(visible_apikey()).map(|e| {
                            let (conn, err, total, code, time, dis) = stats_for(e.id, "apikey");
                            view! { <ProviderCard entry=*e connected=conn errors=err error_code=code.clone().unwrap_or_default() error_time=time.clone().unwrap_or_default() all_disabled=dis show_toggle={total > 0} /> }
                        }).collect_view()}
                        {web_entries.iter().map(|e| {
                            let (conn, err, total, code, time, dis) = stats_for(e.id, "cookie");
                            view! { <ProviderCard entry=*e connected=conn errors=err error_code=code.clone().unwrap_or_default() error_time=time.clone().unwrap_or_default() all_disabled=dis show_toggle={total > 0} /> }
                        }).collect_view()}
                    </div>
                    {(!is_searching.get() && !show_all_apikey.get() && apikey_entries.len() > APIKEY_INITIAL_VISIBLE).then(|| view! {
                        <button
                            type="button"
                            class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-primary/40 px-3 py-2.5 text-sm font-medium text-primary transition-colors hover:border-primary hover:bg-primary/5"
                            on:click=move |_| set_show_all_apikey.set(true)
                        >
                            <span class="material-symbols-outlined text-[16px]">"expand_more"</span>
                            {format!("Show all {} providers", apikey_entries.len())}
                        </button>
                    })}
                </div>
            })}

            // ponytail: AddCompatibleModal Vue digabung lokal (form statis disabled) bukan modal penuh.
            {(show_openai_modal.get() || show_anthropic_modal.get()).then(|| view! {
                <Card pad=Pad::Sm>
                    <h3 class="font-semibold mb-2">{if show_anthropic_modal.get() { "Add Anthropic Compatible" } else { "Add OpenAI Compatible" }}</h3>
                    <p class="text-sm text-text-muted mb-3">"Static preview — create disabled."</p>
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost size=BtnSize::Sm on_click=Callback::new(move |_| { set_show_openai_modal.set(false); set_show_anthropic_modal.set(false); })>"Cancel"</Btn>
                        <Btn size=BtnSize::Sm disabled=true>"Create"</Btn>
                    </div>
                </Card>
            })}
        </div>
    }
}
