//! Port statis 1:1 dari `proxy-pools/page.vue`.
//!
//! ponytail: Save/Delete kini nyata via POST/PUT/DELETE /api/proxy-pools; daftar dari GET nyata dengan fallback preview, sisanya tetap disabled/no-op tanpa toast sukses palsu.
//! Token relay (Vercel/Cloudflare/Deno/Netlify) hanya state lokal modal, tidak
//! disimpan/dikirim ke mana pun.

use leptos::prelude::*;

use super::{Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, ConfirmModal, Modal, Pad, TextInput, ToggleBtn};

#[derive(Clone)]
struct ProxyPool {
    id: String,
    name: String,
    proxy_url: String,
    no_proxy: String,
    is_active: bool,
    typ: String,
    test_status: String,
    last_tested_at: Option<String>,
    last_error: String,
    bound_count: i64,
}

// ponytail: fallback persis bila GET /api/proxy-pools gagal atau bukan array.
const PREVIEW_POOLS: &[(&str, &str, &str, &str, bool, &str, &str, Option<&str>, &str, i64)] = &[
    ("preview-pool-1", "Office Proxy", "http://127.0.0.1:7897", "localhost,127.0.0.1,.internal", true, "manual", "active", Some("2026-01-15T10:30:00.000Z"), "", 2),
    ("preview-pool-2", "Vercel Relay", "https://preview-relay.vercel.app", "", true, "vercel", "unknown", None, "", 0),
    ("preview-pool-3", "Backup Proxy", "socks5://127.0.0.1:1080", "", false, "manual", "error", Some("2026-02-20T14:00:00.000Z"), "Connection timed out", 0),
];

fn preview_pools() -> Vec<ProxyPool> {
    PREVIEW_POOLS
        .iter()
        .map(|(id, name, proxy_url, no_proxy, is_active, typ, test_status, last_tested_at, last_error, bound_count)| ProxyPool {
            id: id.to_string(),
            name: name.to_string(),
            proxy_url: proxy_url.to_string(),
            no_proxy: no_proxy.to_string(),
            is_active: *is_active,
            typ: typ.to_string(),
            test_status: test_status.to_string(),
            last_tested_at: last_tested_at.map(|s| s.to_string()),
            last_error: last_error.to_string(),
            bound_count: *bound_count,
        })
        .collect()
}

fn str_field(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(serde_json::Value::as_str).unwrap_or("").to_string()
}

// ponytail: boundCount tidak ada di row_to_pool/create_proxy_pool; data nyata selalu 0 tanpa fabrikasi.
fn pool_from_api(v: &serde_json::Value) -> Option<ProxyPool> {
    let id = v.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    // ponytail: isActive hilang tak terbaca -> true mengikuti upsert/create (Some(false) saja yang 0).
    let is_active = v.get("isActive").and_then(serde_json::Value::as_bool).unwrap_or(true);
    let typ_value = v.get("type").and_then(serde_json::Value::as_str).map(|s| s.trim()).filter(|s| !s.is_empty());
    Some(ProxyPool {
        id: id.to_string(),
        name: str_field(v, "name"),
        proxy_url: str_field(v, "proxyUrl"),
        no_proxy: str_field(v, "noProxy"),
        is_active,
        typ: typ_value.unwrap_or("http").to_string(),
        test_status: v.get("testStatus").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("unknown").to_string(),
        last_tested_at: v.get("lastTestedAt").and_then(serde_json::Value::as_str).map(|s| s.to_string()),
        last_error: str_field(v, "lastError"),
        bound_count: 0,
    })
}

fn status_variant(status: &str) -> BadgeVariant {
    match status {
        "active" => BadgeVariant::Success,
        "error" => BadgeVariant::Error,
        _ => BadgeVariant::Default,
    }
}

fn api_error_message(e: &crate::api::ApiError) -> String {
    match e {
        crate::api::ApiError::Network(_) => "Tidak dapat terhubung ke server.".to_string(),
        crate::api::ApiError::Status(_, body) => serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(serde_json::Value::as_str).map(|s| s.to_string()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Permintaan gagal. Silakan coba lagi.".to_string()),
        _ => e.to_string(),
    }
}

fn format_date_time(value: Option<&str>) -> String {
    match value {
        None => "Never".to_string(),
        // ponytail: format tanggal lokal tanpa `Date` JS; tampilkan string ISO preview apa adanya (asal toLocaleString).
        Some(v) => v.to_string(),
    }
}

#[component]
pub fn ProxyPoolsPage() -> impl IntoView {
    // ponytail: preview tampil selama loading; diganti GET /api/proxy-pools bila sukses berupa array.
    let (pools, set_pools) = signal(preview_pools());
    let saving = RwSignal::new(false);
    let deleting = RwSignal::new(false);
    let (form_error, set_form_error) = signal(String::new());
    let (page_error, set_page_error) = signal(String::new());
    let (delete_id, set_delete_id) = signal(String::new());
    let refetch_pools = move || {
        let set_pools = set_pools;
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) = crate::api::get_json("/api/proxy-pools").await {
                set_pools.set(items.iter().filter_map(pool_from_api).collect());
            }
        });
    };
    let refetch_pools = StoredValue::new(refetch_pools);
    let pools_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if pools_fired.get_untracked() {
            return;
        }
        pools_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) = crate::api::get_json("/api/proxy-pools").await {
                set_pools.set(items.iter().filter_map(pool_from_api).collect());
            }
        });
    });
    let (status_filter, set_status_filter) = signal("all".to_string());
    let (selected_ids, set_selected_ids) = signal(Vec::<String>::new());
    let (show_relay_menu, set_show_relay_menu) = signal(false);
    let (show_form, set_show_form) = signal(false);
    let (editing_id, set_editing_id) = signal(String::new());
    let (form_name, set_form_name) = signal(String::new());
    let (form_url, set_form_url) = signal(String::new());
    let (form_no_proxy, set_form_no_proxy) = signal(String::new());
    let (form_active, set_form_active) = signal(true);
    let (form_strict, set_form_strict) = signal(false);
    let (show_batch, set_show_batch) = signal(false);
    let (batch_text, set_batch_text) = signal(String::new());
    let (show_vercel, set_show_vercel) = signal(false);
    let (show_cloudflare, set_show_cloudflare) = signal(false);
    let (show_deno, set_show_deno) = signal(false);
    let (show_netlify, set_show_netlify) = signal(false);
    // ponytail: token relay hanya state lokal modal; tidak disimpan, tidak dikirim (deploy disabled/no-op).
    let (vercel_token, set_vercel_token) = signal(String::new());
    let (vercel_project, set_vercel_project) = signal("vercel-relay".to_string());
    let (cf_account, set_cf_account) = signal(String::new());
    let (cf_token, set_cf_token) = signal(String::new());
    let (cf_project, set_cf_project) = signal("cloudflare-relay".to_string());
    let (deno_token, set_deno_token) = signal(String::new());
    let (deno_org, set_deno_org) = signal(String::new());
    let (deno_project, set_deno_project) = signal("deno-relay".to_string());
    let (netlify_token, set_netlify_token) = signal(String::new());
    let (netlify_project, set_netlify_project) = signal("netlify-relay".to_string());
    let (confirm_open, set_confirm_open) = signal(false);

    // ponytail: handler API asal (save/delete/test/toggle/bulk/health/deploy/import) no-op lokal.
    let noop = Callback::<()>::new(move |_| {});

    let visible = move || {
        let f = status_filter.get();
        pools.with(|ps| {
            ps.iter().filter(|p| match f.as_str() {
                "enabled" => p.is_active,
                "disabled" => !p.is_active,
                _ => true,
            }).cloned().collect::<Vec<_>>()
        })
    };
    let active_count = move || pools.with(|ps| ps.iter().filter(|p| p.is_active).count());

    let open_create = move |_| {
        set_form_error.set(String::new());
        set_editing_id.set(String::new());
        set_form_name.set(String::new());
        set_form_url.set(String::new());
        set_form_no_proxy.set(String::new());
        set_form_active.set(true);
        set_form_strict.set(false);
        set_show_form.set(true);
    };
    let open_edit = move |pool: ProxyPool| {
        set_form_error.set(String::new());
        set_editing_id.set(pool.id.to_string());
        set_form_name.set(pool.name.to_string());
        set_form_url.set(pool.proxy_url.to_string());
        set_form_no_proxy.set(pool.no_proxy.to_string());
        set_form_active.set(pool.is_active);
        set_form_strict.set(false);
        set_show_form.set(true);
    };

    let handle_save = Callback::new(move |_| {
        if saving.get_untracked() {
            return;
        }
        saving.set(true);
        set_form_error.set(String::new());
        let editing = editing_id.get_untracked();
        let body = serde_json::json!({
            "name": form_name.get_untracked(),
            "proxyUrl": form_url.get_untracked(),
            "noProxy": form_no_proxy.get_untracked(),
            "isActive": form_active.get_untracked(),
            "strictProxy": form_strict.get_untracked(),
        });
        leptos::task::spawn_local(async move {
            let result = if editing.trim().is_empty() {
                crate::api::post_json("/api/proxy-pools", &body).await
            } else {
                crate::api::put_json(&format!("/api/proxy-pools/{editing}"), &body).await
            };
            saving.set(false);
            match result {
                Ok(_) => {
                    set_show_form.set(false);
                    refetch_pools.get_value()();
                }
                Err(e) => set_form_error.set(api_error_message(&e)),
            }
        });
    });

    let handle_delete = Callback::new(move |_| {
        if deleting.get_untracked() {
            return;
        }
        let id_for_delete = delete_id.get_untracked();
        if id_for_delete.trim().is_empty() {
            return;
        }
        deleting.set(true);
        leptos::task::spawn_local(async move {
            let result = crate::api::delete_json(&format!("/api/proxy-pools/{id_for_delete}")).await;
            deleting.set(false);
            set_confirm_open.set(false);
            match result {
                Ok(_) => refetch_pools.get_value()(),
                Err(e) => set_page_error.set(api_error_message(&e)),
            }
        });
    });

    view! {
        <div class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:gap-6 sm:px-0">
            {move || {
                let msg = page_error.get();
                (!msg.trim().is_empty()).then(|| view! {
                    <p role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{msg}</p>
                })
            }}
            <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                <div class="min-w-0">
                    <h1 class="text-xl font-semibold sm:text-2xl">"Proxy Pools"</h1>
                </div>
                <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
                    <div class="relative">
                        <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="rocket_launch".to_string()
                            on_click=Callback::new(move |_| set_show_relay_menu.update(|v| *v = !*v))>
                            "Deploy Relay"
                            <span class="material-symbols-outlined ml-1 text-[18px]">{move || if show_relay_menu.get() { "expand_less" } else { "expand_more" }}</span>
                        </Btn>
                        {move || if show_relay_menu.get() {
                            Some(view! {
                                <div id="relay-menu" role="menu" aria-label="Deploy relay" class="absolute left-0 top-full z-50 mt-1 w-48 rounded-[16px] lg-menu p-1.5 sm:left-auto sm:right-0">
                                    <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
                                        on:click=move |_| { set_show_cloudflare.set(true); set_show_relay_menu.set(false); }>
                                        <span class="material-symbols-outlined text-[20px] text-orange-500">"cloud"</span>"Cloudflare Relay"
                                    </button>
                                    <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
                                        on:click=move |_| { set_show_vercel.set(true); set_show_relay_menu.set(false); }>
                                        <span class="material-symbols-outlined text-[20px] text-blue-500">"cloud_upload"</span>"Vercel Relay"
                                    </button>
                                    <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
                                        on:click=move |_| { set_show_deno.set(true); set_show_relay_menu.set(false); }>
                                        <span class="material-symbols-outlined text-[20px] text-green-500">"terminal"</span>"Deno Relay"
                                    </button>
                                    <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
                                        on:click=move |_| { set_show_netlify.set(true); set_show_relay_menu.set(false); }>
                                        <span class="material-symbols-outlined text-[20px] text-teal-500">"deployed_code"</span>"Netlify Relay"
                                    </button>
                                </div>
                            }.into_any())
                        } else { None }}
                    </div>
                    <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="upload".to_string()
                        on_click=Callback::new(move |_| { set_batch_text.set(String::new()); set_show_batch.set(true); })>
                        "Batch Import"
                    </Btn>
                    <Btn size=BtnSize::Sm icon="add".to_string() on_click=Callback::new(open_create)>"Add Proxy Pool"</Btn>
                </div>
            </div>

            <Card pad=Pad::Md>
                <div class="mb-4 flex flex-wrap items-center gap-2">
                    <label class="flex items-center gap-2 text-xs text-text-muted">
                        "Status"
                        <select id="proxy-pool-status-filter" class="rounded-lg border border-border bg-background px-2 py-1.5 text-sm text-text-main"
                            prop:value=move || status_filter.get()
                            on:change=move |ev| { set_status_filter.set(event_target_value(&ev)); set_selected_ids.set(Vec::new()); }>
                            <option value="all">"All"</option>
                            <option value="enabled">"Enabled"</option>
                            <option value="disabled">"Disabled"</option>
                        </select>
                    </label>
                    <Badge variant=BadgeVariant::Default>{move || format!("Total: {}", pools.with(|p| p.len()))}</Badge>
                    <Badge variant=BadgeVariant::Success>{move || format!("Active: {}", active_count())}</Badge>
                    <span class="text-xs text-text-muted">{move || format!("Showing {} · Shift+click to select a range", visible().len())}</span>
                </div>

                {move || if !selected_ids.with(|s| s.is_empty()) {
                    let n = selected_ids.with(|s| s.len());
                    Some(view! {
                        <div class="mb-4 flex flex-wrap items-center gap-2 rounded-lg border border-brand-500/30 bg-brand-500/5 px-3 py-2">
                            <span class="material-symbols-outlined text-[18px] text-primary">"checklist"</span>
                            <span class="text-xs font-medium text-primary">{format!("{} selected", n)}</span>
                            <div class="ml-auto flex flex-wrap items-center gap-2">
                                <Btn size=BtnSize::Sm icon="health_and_safety".to_string() disabled=true on_click=noop>"Health Check"</Btn>
                                <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="toggle_on".to_string() disabled=true on_click=noop>"Activate"</Btn>
                                <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="toggle_off".to_string() disabled=true on_click=noop>"Deactivate"</Btn>
                                <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="delete".to_string() on_click=Callback::new(move |_| {
                                    set_page_error.set(String::new());
                                    set_delete_id.set(selected_ids.get().first().cloned().unwrap_or_default());
                                    set_confirm_open.set(true);
                                })>"Delete"</Btn>
                                <Btn size=BtnSize::Sm variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_selected_ids.set(Vec::new()))>"Clear"</Btn>
                            </div>
                        </div>
                    }.into_any())
                } else { None }}

                {move || {
                    let vis = visible();
                    if pools.with(|p| p.is_empty()) {
                        Some(view! {
                            <div class="text-center py-10">
                                <p class="text-text-main font-medium mb-1">"No proxy pool entries yet"</p>
                                <p class="text-sm text-text-muted mb-4">"Create a proxy pool entry, then assign it to connections."</p>
                                <Btn icon="add".to_string() on_click=Callback::new(open_create)>"Add Proxy Pool"</Btn>
                            </div>
                        }.into_any())
                    } else if vis.is_empty() {
                        Some(view! { <p class="py-10 text-center text-sm text-text-muted">"No proxy pools match this status."</p> }.into_any())
                    } else {
                        Some(view! {
                            <div class="flex flex-col divide-y divide-black/[0.04] dark:divide-white/[0.05]">
                                {vis.into_iter().map(|pool| {
                                    let pool_c = pool.clone();
                                    let pool_e = pool.clone();
                                    let pool_id_for_checked = pool.id.clone();
                                    let checked = move || selected_ids.with(|s| s.iter().any(|x| x == &pool_id_for_checked));
                                    let relay_badge = match pool.typ.as_str() {
                                        "vercel" => Some("vercel relay"),
                                        "cloudflare" => Some("cloudflare relay"),
                                        "deno" => Some("deno relay"),
                                        "netlify" => Some("netlify relay"),
                                        _ => None,
                                    };
                                    view! {
                                        <div class="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between">
                                            <div class="flex items-start gap-3 min-w-0 flex-1">
                                                <input type="checkbox" class="mt-1 size-4 shrink-0 rounded border-black/20 dark:border-white/20"
                                                    aria-label=format!("Select {}", pool.name)
                                                    prop:checked=checked
                                                    on:change={
                                                        let pool_id = pool.id.clone();
                                                        move |ev| {
                                                            let on = event_target_checked(&ev);
                                                            if on {
                                                                set_selected_ids.update(|s| if !s.iter().any(|x| x == &pool_id) { s.push(pool_id.clone()); });
                                                            } else {
                                                                set_selected_ids.update(|s| s.retain(|x| x != &pool_id));
                                                            }
                                                        }
                                                    } />
                                                <div class="min-w-0 flex-1">
                                                    <div class="flex items-center gap-2 flex-wrap">
                                                        <p class="min-w-0 max-w-full truncate text-sm font-medium sm:max-w-[18rem]">{pool.name}</p>
                                                        <Badge variant=status_variant(&pool.test_status) dot=true>{pool.test_status.clone()}</Badge>
                                                        <Badge variant=if pool.is_active { BadgeVariant::Success } else { BadgeVariant::Default }>
                                                            {if pool.is_active { "active" } else { "inactive" }}
                                                        </Badge>
                                                        {relay_badge.map(|r| view! { <Badge variant=BadgeVariant::Default>{r}</Badge> })}
                                                        <Badge variant=BadgeVariant::Default>{format!("{} bound", pool.bound_count)}</Badge>
                                                    </div>
                                                    <p class="text-xs text-text-muted truncate mt-1">{pool.proxy_url}</p>
                                                    {if !pool.no_proxy.is_empty() {
                                                        Some(view! { <p class="text-xs text-text-muted truncate">{format!("No proxy: {}", pool.no_proxy)}</p> })
                                                    } else { None }}
                                                    <p class="text-[11px] text-text-muted mt-1">
                                                        {format!("Last tested: {}", format_date_time(pool.last_tested_at.as_deref()))}
                                                        {if !pool.last_error.is_empty() { Some(view! { <span>{format!(" · {}", pool.last_error)}</span> }) } else { None }}
                                                    </p>
                                                </div>
                                            </div>
                                            <div class="flex items-center justify-end gap-1">
                                                <ToggleBtn checked=Signal::derive(move || pool_c.is_active) small=true disabled=true />
                                                <button type="button" class="p-2 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary" title="Test proxy" disabled=true on:click=move |_| {}>
                                                    <span class="material-symbols-outlined text-[18px]">"science"</span>
                                                </button>
                                                <button type="button" class="p-2 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary" title="Edit"
                                                    on:click={let p = pool_e.clone(); move |_| open_edit(p.clone())}>
                                                    <span class="material-symbols-outlined text-[18px]">"edit"</span>
                                                </button>
                                                <button type="button" class="p-2 rounded hover:bg-red-500/10 text-red-500" title="Delete"
                                                    on:click={
                                                        let pool_id = pool.id.clone();
                                                        move |_| {
                                                            set_page_error.set(String::new());
                                                            set_delete_id.set(pool_id.clone());
                                                            set_confirm_open.set(true);
                                                        }
                                                    }>
                                                    <span class="material-symbols-outlined text-[18px]">"delete"</span>
                                                </button>
                                            </div>
                                        </div>
                                    }
                                }).collect_view()}
                            </div>
                        }.into_any())
                    }
                }}
            </Card>

            <Modal open=show_batch title="Batch Import Proxies".to_string() on_close=Callback::new(move |_| set_show_batch.set(false))>
                <div class="flex flex-col gap-4">
                    <div>
                        <label for="batch-proxy-text" class="text-sm font-medium text-text-main mb-1 block">"Paste Proxy List (One per line)"</label>
                        <textarea id="batch-proxy-text" placeholder="http://user:pass@127.0.0.1:7897\n127.0.0.1:7897:user:pass"
                            class="w-full min-h-[180px] py-2.5 px-3.5 text-sm text-text-main lg-inset rounded-[14px] focus:outline-none focus:ring-2 focus:ring-primary/25 focus:border-primary/50 transition-all"
                            prop:value=move || batch_text.get()
                            on:input=move |ev| set_batch_text.set(event_target_value(&ev)) />
                        <p class="text-xs text-text-muted mt-1">"Supported formats: protocol://user:pass@host:port, host:port:user:pass"</p>
                    </div>
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=true on_click=noop>"Import"</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_batch.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_vercel title="Deploy Vercel Relay".to_string() on_close=Callback::new(move |_| set_show_vercel.set(false))>
                <div class="flex flex-col gap-4">
                    <div class="rounded-lg bg-blue-500/5 border border-blue-500/10 p-3 flex flex-col gap-1.5">
                        <p class="text-sm text-text-main font-medium">"What is Vercel Relay?"</p>
                        <p class="text-xs text-text-muted">"Deploys an edge relay function to Vercel. All AI provider requests will be forwarded through Vercel's edge network, masking your real IP from providers."</p>
                        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
                            <li>"Your IP is replaced by Vercel's dynamic edge IPs (hundreds of IPs across 20+ global regions)"</li>
                            <li>"Vercel serves millions of apps — providers can't block Vercel IPs without affecting legitimate traffic"</li>
                            <li>"Free tier: 100GB bandwidth/month, 500K edge invocations"</li>
                            <li>"Deploy multiple relays on different accounts for more IP diversity"</li>
                        </ul>
                    </div>
                    <TextInput label="Vercel API Token".to_string() value=vercel_token placeholder="your-vercel-api-token".to_string() hint="Token is used once for deployment and not stored. Get token →".to_string()
                        input_type="password".to_string()
                        on_input=Callback::new(move |v: String| set_vercel_token.set(v)) />
                    <TextInput label="Project Name".to_string() value=vercel_project placeholder="my-relay".to_string() hint="Unique name for your Vercel project. Leave empty for auto-generated name.".to_string()
                        on_input=Callback::new(move |v: String| set_vercel_project.set(v)) />
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=true on_click=noop>"Deploy"</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_vercel.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_cloudflare title="Deploy Cloudflare Relay".to_string() on_close=Callback::new(move |_| set_show_cloudflare.set(false))>
                <div class="flex flex-col gap-4">
                    <div class="rounded-lg bg-orange-500/5 border border-orange-500/10 p-3 flex flex-col gap-1.5">
                        <p class="text-sm text-text-main font-medium">"What is Cloudflare Relay?"</p>
                        <p class="text-xs text-text-muted">"Deploys a Cloudflare Worker as a proxy relay. All AI provider requests will be forwarded through Cloudflare's global edge network."</p>
                        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
                            <li>"High performance global routing and IP masking via Cloudflare Workers"</li>
                            <li>"Free tier: 100,000 requests per day"</li>
                            <li>"Requires Cloudflare Account ID and a Workers API Token (Edit Workers permission)"</li>
                        </ul>
                    </div>
                    <TextInput label="Account ID".to_string() value=cf_account placeholder="your-cloudflare-account-id".to_string()
                        hint="Found on the right side of the Cloudflare dashboard overview page.".to_string()
                        on_input=Callback::new(move |v: String| set_cf_account.set(v)) />
                    <TextInput label="API Token".to_string() value=cf_token placeholder="your-cloudflare-api-token".to_string()
                        hint="Requires \"Workers Scripts: Edit\" permission. Get token →".to_string() input_type="password".to_string()
                        on_input=Callback::new(move |v: String| set_cf_token.set(v)) />
                    <TextInput label="Worker Name".to_string() value=cf_project placeholder="my-relay".to_string()
                        hint="Unique name for your Cloudflare Worker. Leave empty for auto-generated name.".to_string()
                        on_input=Callback::new(move |v: String| set_cf_project.set(v)) />
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=true on_click=noop>"Deploy Worker"</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_cloudflare.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_deno title="Deploy Deno Relay".to_string() on_close=Callback::new(move |_| set_show_deno.set(false))>
                <div class="flex flex-col gap-4">
                    <div class="rounded-lg bg-black/5 dark:bg-white/5 border border-black/10 dark:border-white/10 p-3 flex flex-col gap-1.5">
                        <p class="text-sm text-text-main font-medium">"What is Deno Relay?"</p>
                        <p class="text-xs text-text-muted">"Deploys a relay worker to Deno Deploy's global edge network. All AI provider requests are forwarded through Deno's edge, masking your real IP."</p>
                        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
                            <li>"Deno Deploy v2 runs on a high-performance global edge network"</li>
                            <li>"Free tier: 1M requests & 100GiB outbound traffic per month"</li>
                            <li>"No per-request CPU time limits (unlike Vercel/Cloudflare)"</li>
                            <li>"Support up to 20 active apps & 50 custom domains"</li>
                            <li>"Deploy multiple relays for maximum IP diversity"</li>
                        </ul>
                    </div>
                    <TextInput label="Deno Deploy API Token".to_string() value=deno_token placeholder="ddo_xxxxxxxxxxxxxxxx".to_string()
                        hint="Token is used once for deployment, not stored. Found in Organization Settings.".to_string() input_type="password".to_string()
                        on_input=Callback::new(move |v: String| set_deno_token.set(v)) />
                    <TextInput label="Organization Domain".to_string() value=deno_org placeholder="your-org.deno.net".to_string()
                        hint="Organization's default domain. Your relay URL will be in the format: https://my-relay.your-org.deno.net".to_string()
                        on_input=Callback::new(move |v: String| set_deno_org.set(v)) />
                    <TextInput label="App Name".to_string() value=deno_project placeholder="deno-relay".to_string()
                        hint="Unique app name. Leave empty for auto-generated name.".to_string()
                        on_input=Callback::new(move |v: String| set_deno_project.set(v)) />
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=true on_click=noop>"Deploy Relay"</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_deno.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_netlify title="Deploy Netlify Relay".to_string() on_close=Callback::new(move |_| set_show_netlify.set(false))>
                <div class="flex flex-col gap-4">
                    <div class="rounded-lg bg-teal-500/5 border border-teal-500/10 p-3 flex flex-col gap-1.5">
                        <p class="text-sm text-text-main font-medium">"What is Netlify Relay?"</p>
                        <p class="text-xs text-text-muted">"Deploys a serverless relay function to Netlify's global edge network. All AI provider requests are forwarded through Netlify's edge, masking your real IP."</p>
                        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
                            <li>"Runs on Netlify Functions with a 60-second execution limit and streaming support"</li>
                            <li>"Free tier: 125,000 function invocations and 100GB bandwidth per month"</li>
                            <li>"Relay URL format: https://your-site.netlify.app/.netlify/functions/relay"</li>
                            <li>"Deploy multiple relays on different accounts for more IP diversity"</li>
                        </ul>
                    </div>
                    <TextInput label="Netlify API Token".to_string() value=netlify_token placeholder="nfp_xxxxxxxxxxxxxxxx".to_string()
                        hint="Token is used once for deployment and not stored. Get token →".to_string() input_type="password".to_string()
                        on_input=Callback::new(move |v: String| set_netlify_token.set(v)) />
                    <TextInput label="Site Name".to_string() value=netlify_project placeholder="netlify-relay".to_string()
                        hint="Unique site name (lowercase letters, numbers, hyphens). Your relay URL will be https://site-name.netlify.app/.netlify/functions/relay".to_string()
                        on_input=Callback::new(move |v: String| set_netlify_project.set(v)) />
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=true on_click=noop>"Deploy"</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_netlify.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_form title=move || if editing_id.get().is_empty() { "Add Proxy Pool".to_string() } else { "Edit Proxy Pool".to_string() }
                on_close=Callback::new(move |_| set_show_form.set(false))>
                <div class="flex flex-col gap-4">
                    <TextInput label="Name".to_string() value=form_name placeholder="Office Proxy".to_string()
                        on_input=Callback::new(move |v: String| set_form_name.set(v)) />
                    <TextInput label="Proxy URL".to_string() value=form_url placeholder="http://127.0.0.1:7897".to_string()
                        on_input=Callback::new(move |v: String| set_form_url.set(v)) />
                    <TextInput label="No Proxy".to_string() value=form_no_proxy placeholder="localhost,127.0.0.1,.internal".to_string()
                        hint="Comma-separated hosts/domains to bypass proxy".to_string()
                        on_input=Callback::new(move |v: String| set_form_no_proxy.set(v)) />
                    <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
                        <div>
                            <p class="font-medium text-sm">"Active"</p>
                            <p class="text-xs text-text-muted">"Inactive pools are ignored by runtime resolution."</p>
                        </div>
                        <ToggleBtn checked=form_active on_change=Callback::new(move |v: bool| set_form_active.set(v)) />
                    </div>
                    <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
                        <div>
                            <p class="font-medium text-sm">"Strict Proxy"</p>
                            <p class="text-xs text-text-muted">"Fail request if proxy is unreachable instead of falling back to direct."</p>
                        </div>
                        <ToggleBtn checked=form_strict on_change=Callback::new(move |v: bool| set_form_strict.set(v)) />
                    </div>
                    {move || {
                        let msg = form_error.get();
                        (!msg.trim().is_empty()).then(|| view! {
                            <p role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{msg}</p>
                        })
                    }}
                    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Btn class="w-full" disabled=move || saving.get() on_click=handle_save>Save</Btn>
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_form.set(false))>"Cancel"</Btn>
                    </div>
                </div>
            </Modal>

            <ConfirmModal open=confirm_open title="Confirm".to_string() message="".to_string() variant=BadgeVariant::Error
                on_close=Callback::new(move |_| set_confirm_open.set(false)) on_confirm=handle_delete />
        </div>
    }
}
