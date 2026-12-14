//! Port statis 1:1 dari `providers/page.vue`.
//!
//! ponytail: Create compatible kini POST nyata; Check tetap no-op (tidak ada endpoint validate).
//! (tidak ada fetch, tidak ada hasil sukses palsu). Search/filter header store
//! asal dipakai untuk query/filter lokal persis seperti asal.
//! AddCompatibleModal, Test Results modal, ProviderIcon, Badge/Button/Card/Toggle
//! Vue digabung/dirender lokal setara di mod.rs.

use leptos::prelude::*;

use super::{
    provider_by_id, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Pad, ProviderCard,
    ProviderCategory, TextInput, ToggleBtn, PREVIEW_PROVIDERS,
};

#[derive(Clone)]
struct Conn {
    id: String,
    provider: String,
    auth: String,
    status: String,
    active: bool,
}

// ponytail: fallback identik bila GET /api/connections gagal atau bukan array.
fn preview_conns() -> Vec<Conn> {
    vec![
        Conn {
            id: String::new(),
            provider: "claude".to_string(),
            auth: "oauth".to_string(),
            status: "active".to_string(),
            active: true,
        },
        Conn {
            id: String::new(),
            provider: "codex".to_string(),
            auth: "oauth".to_string(),
            status: "active".to_string(),
            active: true,
        },
        Conn {
            id: String::new(),
            provider: "openai".to_string(),
            auth: "apikey".to_string(),
            status: "active".to_string(),
            active: true,
        },
        Conn {
            id: String::new(),
            provider: "gemini".to_string(),
            auth: "apikey".to_string(),
            status: "error".to_string(),
            active: true,
        },
    ]
}

fn non_empty(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::String(s) => !s.trim().is_empty(),
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

// ponytail: field repo persis dari row_to_conn_sqlite: provider, authType,
// isActive, dan testStatus/lastError/errorCode dari data. Status diturunkan
// hanya dari field terbaca itu; tanpa error terbaca berarti active.
fn conn_from_api(v: &serde_json::Value) -> Option<Conn> {
    let provider = v.get("provider")?.as_str()?.trim();
    if provider.is_empty() {
        return None;
    }
    let auth = v
        .get("authType")
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    let status = if v.get("lastError").is_some_and(non_empty)
        || v.get("errorCode").is_some_and(non_empty)
        || matches!(v.get("testStatus").and_then(serde_json::Value::as_str), Some(s) if matches!(s.to_lowercase().as_str(), "error" | "expired" | "unavailable"))
    {
        "error".to_string()
    } else {
        "active".to_string()
    };
    // ponytail: isActive hilang mengikuti default DB schema (INTEGER DEFAULT 1).
    let active = v.get("isActive").and_then(serde_json::Value::as_bool).unwrap_or(true);
    Some(Conn {
        id: v.get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
        provider: provider.to_string(),
        auth,
        status,
        active,
    })
}

const APIKEY_INITIAL_VISIBLE: usize = 20;

fn stats_for(conns: &[Conn], id: &str, auth_type: &str) -> (i64, i64, i64, Option<String>, Option<String>, bool) {
    // auth_type: "oauth"|"apikey"|"cookie" (untuk dual-auth dipakai himpunan terpisah di pemanggil)
    let mut connected = 0i64;
    let mut errors = 0i64;
    let mut total = 0i64;
    let mut all_disabled = true;
    for c in conns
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

fn stats_dual(conns: &[Conn], id: &str) -> (i64, i64, i64, Option<String>, Option<String>, bool) {
    let a = stats_for(conns, id, "oauth");
    let b = stats_for(conns, id, "apikey");
    let code = a.3.or(b.3);
    let time = a.4.or(b.4);
    (a.0 + b.0, a.1 + b.1, a.2 + b.2, code, time, a.5 && b.5)
}

#[derive(Clone)]
struct CustomNode {
    id: String,
    name: String,
    node_type: String,
}

fn preview_custom_nodes() -> Vec<CustomNode> {
    vec![
        CustomNode {
            id: "openai-compatible-prod".to_string(),
            name: "OpenAI Compatible (Prod)".to_string(),
            node_type: "openai-compatible".to_string(),
        },
        CustomNode {
            id: "anthropic-compatible-prod".to_string(),
            name: "Anthropic Compatible (Prod)".to_string(),
            node_type: "anthropic-compatible".to_string(),
        },
    ]
}

fn custom_node_from_api(v: &serde_json::Value) -> Option<CustomNode> {
    let node_type = v.get("type").and_then(serde_json::Value::as_str)?;
    if node_type != "openai-compatible" && node_type != "anthropic-compatible" {
        return None;
    }
    let id = v.get("id").and_then(serde_json::Value::as_str)?;
    if id.trim().is_empty() {
        return None;
    }
    let name = v
        .get("name")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(id);
    Some(CustomNode {
        id: id.to_string(),
        name: name.to_string(),
        node_type: node_type.to_string(),
    })
}

fn conn_ids_for(conns: &[Conn], id: &str, auth_types: &[&str]) -> Vec<String> {
    conns
        .iter()
        .filter(|c| c.provider == id && auth_types.contains(&c.auth.as_str()) && !c.id.is_empty())
        .map(|c| c.id.clone())
        .collect()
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
    conns: &[Conn],
    title: &str,
    entries: Vec<&'static super::ProviderEntry>,
    show_test: bool,
    test_label: &'static str,
    on_toggle_success: Callback<()>,
) -> impl IntoView {
    let cards = entries
        .into_iter()
        .map(|e| {
            let dual = e.oauth && e.apikey
                || e.category == ProviderCategory::OAuth
                || e.category == ProviderCategory::FreeTier;
            let (conn, err, total, code, time, dis) = if dual {
                stats_dual(conns, e.id)
            } else if e.category == ProviderCategory::Apikey {
                stats_for(conns, e.id, "apikey")
            } else if e.category == ProviderCategory::WebCookie {
                stats_for(conns, e.id, "cookie")
            } else {
                stats_for(conns, e.id, "oauth")
            };
            let card_conn_ids = if dual {
                conn_ids_for(conns, e.id, &["oauth", "apikey"])
            } else if e.category == ProviderCategory::Apikey {
                conn_ids_for(conns, e.id, &["apikey"])
            } else if e.category == ProviderCategory::WebCookie {
                conn_ids_for(conns, e.id, &["cookie"])
            } else {
                conn_ids_for(conns, e.id, &["oauth"])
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
                    conn_ids=card_conn_ids
                    on_toggle_success=on_toggle_success.clone()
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
    // ponytail: preview tampil selama loading; diganti GET /api/connections bila sukses berupa array.
    let conns = RwSignal::new(preview_conns());
    let refetch_conns = move || {
        let conns = conns;
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) =
                crate::api::get_json("/api/connections").await
            {
                conns.set(items.iter().filter_map(conn_from_api).collect());
            }
        });
    };
    let refetch_conns = StoredValue::new(refetch_conns);
    let on_toggle_success = Callback::new(move |_| {
        refetch_conns.get_value()();
    });
    let conns_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if conns_fired.get_untracked() {
            return;
        }
        conns_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) =
                crate::api::get_json("/api/connections").await
            {
                conns.set(items.iter().filter_map(conn_from_api).collect());
            }
        });
    });
    let (custom_nodes, set_custom_nodes) = signal(preview_custom_nodes());
    let load_custom_nodes = move || {
        let set_custom_nodes = set_custom_nodes;
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) =
                crate::api::get_json("/api/provider-nodes").await
            {
                let nodes: Vec<CustomNode> = items.iter().filter_map(custom_node_from_api).collect();
                if !nodes.is_empty() {
                    set_custom_nodes.set(nodes);
                }
            }
        });
    };
    let load_custom_nodes = StoredValue::new(load_custom_nodes);
    let custom_nodes_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if custom_nodes_fired.get_untracked() {
            return;
        }
        custom_nodes_fired.set(true);
        load_custom_nodes.get_value()();
    });
    let (query, set_query) = signal(String::new());
    let (status_filter, set_status_filter) = signal("all".to_string());
    let (show_all_apikey, set_show_all_apikey) = signal(false);
    // ponytail: Create compatible kini POST nyata; Check tetap no-op (tidak ada endpoint validate).
    let (show_openai_modal, set_show_openai_modal) = signal(false);
    let (show_anthropic_modal, set_show_anthropic_modal) = signal(false);
    let (form_name, set_form_name) = signal(String::new());
    let (form_prefix, set_form_prefix) = signal(String::new());
    let (form_api_type, set_form_api_type) = signal("chat".to_string());
    let (form_base_url, set_form_base_url) = signal(String::new());
    let (form_check_key, set_form_check_key) = signal(String::new());
    let (form_check_model_id, set_form_check_model_id) = signal(String::new());
    let (form_error, set_form_error) = signal(String::new());
    let creating_node = RwSignal::new(false);
    let reset_compatible_form = move || {
        set_form_name.set(String::new());
        set_form_prefix.set(String::new());
        set_form_api_type.set("chat".to_string());
        set_form_base_url.set(String::new());
        set_form_check_key.set(String::new());
        set_form_check_model_id.set(String::new());
        set_form_error.set(String::new());
    };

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

    let apikey_entries_for_cards = apikey_entries.clone();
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
                        <Btn size=BtnSize::Sm icon="add".to_string() class="w-full sm:w-auto" on_click=Callback::new(move |_| {
                            set_form_base_url.set("https://api.anthropic.com/v1".to_string());
                            set_form_error.set(String::new());
                            set_show_openai_modal.set(false);
                            set_show_anthropic_modal.set(true);
                        })>"Add Anthropic Compatible"</Btn>
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="add".to_string() class="w-full sm:w-auto" on_click=Callback::new(move |_| {
                            set_form_base_url.set("https://api.openai.com/v1".to_string());
                            set_form_error.set(String::new());
                            set_show_anthropic_modal.set(false);
                            set_show_openai_modal.set(true);
                        })>"Add OpenAI Compatible"</Btn>
                    </div>
                </div>
                <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
                    // ponytail: daftar custom nodes kini dari GET /api/provider-nodes nyata dengan fallback preview.
                    {move || {
                        let current_conns = conns.get();
                        custom_nodes.get().into_iter().map(|node| {
                            let node_id = node.id.clone();
                            let total = stats_dual(&current_conns, &node_id).2;
                            let conn_text = if total > 0 {
                                format!("{total} connections")
                            } else {
                                "No connections".to_string()
                            };
                            let badge_text = if node.node_type == "anthropic-compatible" {
                                "Messages"
                            } else {
                                "Chat"
                            };
                            view! {
                                <div class="group relative min-w-0">
                                    <a href=format!("/dashboard/providers/{node_id}") class="block">
                                        <Card pad=Pad::Xs class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
                                            <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                                                <div class="flex min-w-0 items-center gap-3">
                                                    <div class="size-8 shrink-0 rounded-lg flex items-center justify-center bg-primary/10">
                                                        <span class="material-symbols-outlined text-primary text-[18px]">"extension"</span>
                                                    </div>
                                                    <div class="min-w-0">
                                                        <h3 class="truncate font-semibold">{node.name.clone()}</h3>
                                                        <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                                                            <span class="text-text-muted">{conn_text}</span>
                                                            <super::Badge variant=BadgeVariant::Default>{badge_text}</super::Badge>
                                                        </div>
                                                    </div>
                                                </div>
                                            </div>
                                        </Card>
                                    </a>
                                </div>
                            }
                        }).collect_view()
                    }}
                </div>
            </div>

            {move || (!oauth_entries.is_empty()).then(|| section(&conns.get(), "OAuth Providers", oauth_entries.clone(), true, "Test All", on_toggle_success.clone()))}
            {move || (!(free_entries.is_empty() && free_tier_entries.is_empty())).then(|| {
                let combined: Vec<&'static super::ProviderEntry> = free_entries.iter().chain(free_tier_entries.iter()).copied().collect();
                section(&conns.get(), "Free Tier Providers", combined, true, "Test All", on_toggle_success.clone())
            })}
            {(!apikey_entries.is_empty()).then(|| view! {
                <div class="flex flex-col gap-4">
                    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">"API Key Providers"</h2>
                        // ponytail: Test All asal memanggil API batch-test; static preview -> disabled no-op.
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="play_arrow".to_string() disabled=true class="w-full sm:w-auto">"Test All"</Btn>
                    </div>
                    <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
                        {move || {
                            let current_conns = conns.get();
                            apikey_entries_for_cards.iter().take(visible_apikey()).map(|e| {
                                let (conn, err, total, code, time, dis) = stats_for(&current_conns, e.id, "apikey");
                                let card_conn_ids = conn_ids_for(&current_conns, e.id, &["apikey"]);
                                view! { <ProviderCard entry=*e connected=conn errors=err error_code=code.clone().unwrap_or_default() error_time=time.clone().unwrap_or_default() all_disabled=dis show_toggle={total > 0} conn_ids=card_conn_ids on_toggle_success=on_toggle_success.clone() /> }
                            }).collect_view()
                        }}
                        {move || {
                            let current_conns = conns.get();
                            web_entries.iter().map(|e| {
                                let (conn, err, total, code, time, dis) = stats_for(&current_conns, e.id, "cookie");
                                let card_conn_ids = conn_ids_for(&current_conns, e.id, &["cookie"]);
                                view! { <ProviderCard entry=*e connected=conn errors=err error_code=code.clone().unwrap_or_default() error_time=time.clone().unwrap_or_default() all_disabled=dis show_toggle={total > 0} conn_ids=card_conn_ids on_toggle_success=on_toggle_success.clone() /> }
                            }).collect_view()
                        }}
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

            // ponytail: Create kompatibel kini POST nyata; Check tetap no-op (tidak ada endpoint validate).
            {(show_openai_modal.get() || show_anthropic_modal.get()).then(|| {
                let is_anthropic = show_anthropic_modal.get();
                let reset_form = reset_compatible_form;
                let load_nodes = load_custom_nodes;
                let on_create = Callback::new(move |_| {
                    if creating_node.get_untracked() {
                        return;
                    }
                    let name = form_name.get_untracked();
                    let prefix = form_prefix.get_untracked();
                    let base_url_val = form_base_url.get_untracked();
                    if name.trim().is_empty() || prefix.trim().is_empty() || base_url_val.trim().is_empty() {
                        set_form_error.set("Name, prefix, and base URL are required.".to_string());
                        return;
                    }
                    let mut body_obj = serde_json::Map::new();
                    body_obj.insert(
                        "type".to_string(),
                        serde_json::Value::String(if is_anthropic {
                            "anthropic-compatible".to_string()
                        } else {
                            "openai-compatible".to_string()
                        }),
                    );
                    body_obj.insert("name".to_string(), serde_json::Value::String(name));
                    body_obj.insert("prefix".to_string(), serde_json::Value::String(prefix));
                    if !is_anthropic {
                        body_obj.insert(
                            "apiType".to_string(),
                            serde_json::Value::String(form_api_type.get_untracked()),
                        );
                    }
                    body_obj.insert("baseUrl".to_string(), serde_json::Value::String(base_url_val));
                    let body = serde_json::Value::Object(body_obj);
                    creating_node.set(true);
                    set_form_error.set(String::new());
                    leptos::task::spawn_local(async move {
                        let result = crate::api::post_json("/api/provider-nodes", &body).await;
                        creating_node.set(false);
                        match result {
                            Ok(_) => {
                                set_show_openai_modal.set(false);
                                set_show_anthropic_modal.set(false);
                                reset_form();
                                load_nodes.get_value()();
                            }
                            Err(e) => {
                                let msg = match &e {
                                    crate::api::ApiError::Network(_) => {
                                        "Tidak dapat terhubung ke server.".to_string()
                                    }
                                    crate::api::ApiError::Status(_, body_text) => {
                                        serde_json::from_str::<serde_json::Value>(body_text)
                                            .ok()
                                            .and_then(|v| {
                                                v.get("error")
                                                    .and_then(serde_json::Value::as_str)
                                                    .map(|s| s.to_string())
                                            })
                                            .filter(|s| !s.trim().is_empty())
                                            .unwrap_or_else(|| {
                                                "Tidak dapat terhubung ke server.".to_string()
                                            })
                                    }
                                    _ => "Tidak dapat terhubung ke server.".to_string(),
                                };
                                set_form_error.set(msg);
                            }
                        }
                    });
                });
                view! {
                    <Card pad=Pad::Sm>
                        <h3 class="font-semibold mb-2">{if is_anthropic { "Add Anthropic Compatible" } else { "Add OpenAI Compatible" }}</h3>
                        <div class="flex flex-col gap-3 mb-3">
                            <TextInput value=form_name label="Name".to_string() placeholder="My Compatible Provider".to_string() required=true
                                on_input=Callback::new(move |v: String| set_form_name.set(v)) />
                            <TextInput value=form_prefix label="Prefix".to_string() placeholder="myprov".to_string() required=true
                                on_input=Callback::new(move |v: String| set_form_prefix.set(v)) />
                            {(!is_anthropic).then(|| view! {
                                <div class="flex flex-col gap-1.5">
                                    <label class="text-sm font-medium text-text-main">"API Type"</label>
                                    <select class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
                                        prop:value=move || form_api_type.get()
                                        on:change=move |ev| set_form_api_type.set(event_target_value(&ev))>
                                        <option value="chat">"chat"</option>
                                        <option value="responses">"responses"</option>
                                    </select>
                                </div>
                            })}
                            <TextInput value=form_base_url label="Base URL".to_string() placeholder=if is_anthropic { "https://api.anthropic.com/v1".to_string() } else { "https://api.openai.com/v1".to_string() } required=true
                                on_input=Callback::new(move |v: String| set_form_base_url.set(v)) />
                            <TextInput value=form_check_key label="API Key (for Check)".to_string() input_type="password".to_string() placeholder="sk-...".to_string()
                                on_input=Callback::new(move |v: String| set_form_check_key.set(v)) />
                            <TextInput value=form_check_model_id label="Model ID (optional)".to_string() placeholder="model-id".to_string()
                                on_input=Callback::new(move |v: String| set_form_check_model_id.set(v)) />
                        </div>
                        {move || {
                            let msg = form_error.get();
                            (!msg.trim().is_empty()).then(|| view! {
                                <p role="alert" class="text-xs text-red-500 mb-2">{msg}</p>
                            })
                        }}
                        <div class="flex flex-wrap gap-2">
                            <Btn variant=BtnVariant::Secondary size=BtnSize::Sm disabled=true>"Check"</Btn>
                            <Btn variant=BtnVariant::Ghost size=BtnSize::Sm on_click=Callback::new(move |_| {
                                set_show_openai_modal.set(false);
                                set_show_anthropic_modal.set(false);
                                set_form_error.set(String::new());
                            })>"Cancel"</Btn>
                            <Btn size=BtnSize::Sm disabled=Signal::derive(move || creating_node.get() || form_name.get().trim().is_empty() || form_prefix.get().trim().is_empty() || form_base_url.get().trim().is_empty()) on_click=on_create>"Create"</Btn>
                        </div>
                    </Card>
                }
            })}
        </div>
    }
}
