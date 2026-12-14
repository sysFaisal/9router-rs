//! Port statis 1:1 dari `providers/[id]/page.vue`.
//!
//! ponytail: connections kini dari GET /api/connections nyata dengan fallback preview; models/disabled kini nyata GET+POST+DELETE dengan rollback snapshot; fetch nodes/proxy/settings/aliases/custom/test tetap preview lokal kecil, semua save/delete/test/import/thinking/strategy/
//! autoping action asal memanggil API -> lokal no-op atau state lokal saja (tidak
//! ada fetch, tidak ada sukses palsu, tidak ada token tersimpan). Shared
//! OAuthModal/KiroOAuthWrapper/CursorAuthModal/ZedAuthModal/XiaomiMimoAuthModal/
//! IFlowCookieModal/GitLabAuthModal/EditConnectionModal/NoAuthProxyCard dipakai
//! langsung bila sudah terport L5/L9 (aliran OAuth di dalamnya non-operasional di
//! slice statis); Select thinking-mode lokal dipertahankan karena styling pill
//! khusus berbeda dari Select shared; file shared tidak diubah.
//! Subkomponen Vue [id]/* dan components/* (ConnectionRow, ModelRow,
//! CustomConfigCard, CompatibleModelsSection, AddApiKeyModal, dsb.) digabung
//! setara di file ini; modal CRUD besar (Add/Edit/OAuth/Bulk import) hanya tombol
//! disabled/no-op.

use leptos::prelude::*;

use super::{
    provider_by_id, Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, ConfirmModal, Modal,
    ModalSize, Pad, ProviderIconImg, ToggleBtn,
};

#[derive(Clone, PartialEq)]
struct Conn {
    id: String,
    name: String,
    auth: String,
    active: bool,
    priority: i64,
}

fn preview_conns(is_oauth: bool) -> Vec<Conn> {
    let (first_name, second_name, auth) = if is_oauth {
        ("work@example.com", "personal@example.com", "oauth")
    } else {
        ("Production Key", "Dev Key", "apikey")
    };
    vec![
        Conn {
            id: "conn-1".to_string(),
            name: first_name.to_string(),
            auth: auth.to_string(),
            active: true,
            priority: 1,
        },
        Conn {
            id: "conn-2".to_string(),
            name: second_name.to_string(),
            auth: auth.to_string(),
            active: true,
            priority: 2,
        },
    ]
}

fn conn_from_api(v: &serde_json::Value, index: usize) -> Option<Conn> {
    let id = v.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let name = v
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("email").and_then(serde_json::Value::as_str).map(|s| s.trim()).filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string();
    Some(Conn {
        id: id.to_string(),
        name,
        auth: v
            .get("authType")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_default(),
        // ponytail: isActive hilang mengikuti upsert (Some(false) saja yang mati).
        active: v.get("isActive").and_then(serde_json::Value::as_bool).unwrap_or(true),
        priority: v.get("priority").and_then(serde_json::Value::as_i64).unwrap_or(index as i64 + 1),
    })
}

fn caps_for(model: &str) -> (bool, bool) {
    let id = model.to_lowercase();
    let vision = ["vision", "gpt-4o", "gpt-5", "gemini", "claude", "llava"]
        .iter()
        .any(|k| id.contains(k))
        || id.contains("qwen") && id.contains("vl");
    let reasoning = [
        "reason", "thinking", "o1", "o3", "o4", "r1", "deepseek", "claude", "gpt-5", "kimi", "glm",
        "qwen3",
    ]
    .iter()
    .any(|k| id.contains(k))
        || id.contains("gemini-2.5");
    (vision, reasoning)
}

fn thinking_levels(model: &str) -> Option<Vec<&'static str>> {
    let id = model.to_lowercase();
    if id.contains("gpt-5") || id.contains("codex") {
        Some(vec!["minimal", "low", "medium", "high", "xhigh"])
    } else if id.contains("gemini-3") {
        Some(vec!["minimal", "low", "medium", "high"])
    } else if id.contains("gemini") {
        Some(vec!["low", "medium", "high"])
    } else if id.contains("deepseek") {
        Some(vec!["high", "max"])
    } else if id.contains("kimi") || id.contains("claude") {
        Some(vec!["low", "medium", "high", "max"])
    } else if id.contains("glm") || id.contains("zai") {
        Some(vec!["thinking"])
    } else {
        None
    }
}

fn oauth_label(id: &str) -> &'static str {
    match id {
        "xai" => "Grok Build OAuth",
        "grok-cli" => "Grok CLI Device Login",
        "kimi" => "Kimi Coding OAuth",
        "opencode-go" | "opencode-zen" => "OpenCode Console Sign-in",
        "opendesign-go" => "OpenDesign Sign-in",
        _ => "OAuth",
    }
}

fn apikey_label(id: &str) -> &'static str {
    match id {
        "xai" => "xAI API Key",
        "kimi" => "Kimi API Key",
        "qoder" | "qoder-cn" => "PAT",
        _ => "API Key",
    }
}

#[allow(dead_code)]
const RECONNECT_UNSUPPORTED: &[&str] = &[
    "kiro",
    "cursor",
    "zed",
    "gitlab",
    "codex",
    "xai",
    "trae",
    "windsurf",
    "xiaomi-mimo",
];
const WEB_LOGIN: &[&str] = &[
    "grok-web",
    "chatgpt-web",
    "gemini-web",
    "muse-web",
    "deepseek-web",
    "uc-web",
];

#[component]
fn ConnectionRowView(
    name: String,
    auth_label: String,
    priority: i64,
    #[prop(into)] active: Signal<bool>,
    #[prop(optional)] on_toggle: Option<Callback<bool>>,
    #[prop(default = false)] is_oauth: bool,
) -> impl IntoView {
    let _ = priority;
    view! {
        <div class="flex min-w-0 items-center gap-3 py-2">
            <span class="material-symbols-outlined text-primary text-[18px]">{if is_oauth { "lock" } else { "key" }}</span>
            <div class="min-w-0 flex-1">
                <p class="truncate text-sm font-medium text-text-main">{name.clone()}</p>
                <p class="text-xs text-text-muted">{auth_label.clone()}</p>
            </div>
            <Badge variant=BadgeVariant::Success dot=true>"Active"</Badge>
            // ponytail: edit/reconnect/delete asal memanggil API/shared modal; static preview -> disabled no-op.
            <ToggleBtn checked=active small=true on_change=Callback::new(move |v: bool| if let Some(cb) = on_toggle { cb.run(v); }) />
            <Btn variant=BtnVariant::Ghost size=BtnSize::Sm disabled=true>"Edit"</Btn>
            <Btn variant=BtnVariant::Ghost size=BtnSize::Sm disabled=true icon="delete".to_string()>"Delete"</Btn>
        </div>
    }
}

#[component]
fn ModelRowView(
    model_id: String,
    full_model: String,
    display_name: String,
    is_free: bool,
    #[prop(default = false)] disabled_model: bool,
    #[prop(optional)] on_disable: Option<Callback<()>>,
) -> impl IntoView {
    let (vision, reasoning) = caps_for(&model_id);
    let caps = super::caps_badges(vision, reasoning);
    let _ = disabled_model;
    view! {
        <div class="group w-full sm:w-auto min-w-0 max-w-full rounded-lg border border-border px-3 py-2 hover:bg-sidebar/50">
            <div class="flex min-w-0 items-start gap-2 sm:items-center">
                <span class="material-symbols-outlined shrink-0 text-base mt-0.5 sm:mt-0 text-text-muted">"smart_toy"</span>
                <div class="flex min-w-0 flex-1 flex-col gap-1">
                    <code class="w-fit max-w-full break-all rounded bg-sidebar px-1.5 py-0.5 font-mono text-xs text-text-muted sm:max-w-[360px] sm:truncate">{full_model.clone()}</code>
                    <span class="flex min-w-0 items-center text-[9px] gap-1 pl-1">
                        <span class="break-all sm:truncate text-[9px] italic text-text-muted/70">{display_name.clone()}</span>
                        {caps}
                        {is_free.then(|| view! { <Badge variant=BadgeVariant::Success>"FREE"</Badge> })}
                    </span>
                </div>
                <div class="flex shrink-0 items-center gap-0.5 sm:gap-1">
                    // ponytail: test/copy asal memanggil API/clipboard; static preview -> disabled no-op (tidak ada hasil palsu).
                    <button type="button" disabled=true aria-label=format!("Test {full_model}") class="rounded p-0.5 text-text-muted transition-opacity opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 disabled:opacity-50">
                        <span class="material-symbols-outlined text-base">"science"</span>
                    </button>
                    <button type="button" disabled=true aria-label=format!("Copy {full_model}") class="rounded p-0.5 text-text-muted hover:bg-sidebar hover:text-primary disabled:opacity-50">
                        <span class="material-symbols-outlined text-base">"content_copy"</span>
                    </button>
                    {on_disable.map(|cb| view! {
                        <button
                            type="button"
                            aria-label=format!("Disable {full_model}")
                            title="Disable this model"
                            class="rounded p-0.5 text-text-muted opacity-100 transition-opacity hover:bg-red-500/10 hover:text-red-500 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
                            on:click=move |_| cb.run(())
                        >
                            <span class="material-symbols-outlined text-base">"close"</span>
                        </button>
                    })}
                </div>
            </div>
        </div>
    }
}

// CustomConfigCard digabung lokal: header kustom statis, Save disabled.
#[component]
fn CustomConfigCardView() -> impl IntoView {
    let (expanded, set_expanded) = signal(false);
    let (rows, set_rows) = signal(vec![("x-client-name".to_string(), "9router".to_string())]);
    view! {
        <Card pad=Pad::Xs>
            <button type="button" class="flex w-full items-center justify-between text-left" on:click=move |_| set_expanded.update(|v| *v = !*v)>
                <div class="flex items-center gap-2">
                    <span class="material-symbols-outlined text-primary text-[20px]">"tune"</span>
                    <span class="text-sm font-semibold">"Custom Headers"</span>
                </div>
                <span class="material-symbols-outlined text-text-muted">{move || if expanded.get() { "expand_less" } else { "expand_more" }}</span>
            </button>
            <Show when=move || expanded.get()>
                <div class="mt-3 border-t border-border pt-3">
                    <div class="flex flex-col gap-2">
                        {move || rows.get().into_iter().enumerate().map(|(i, (n, v))| view! {
                            <div class="flex items-center gap-2">
                                <input value=n.clone() spellcheck="false" class="w-44 rounded-md border border-border bg-background px-2 py-1.5 text-sm focus:border-brand-500 focus:outline-none" on:input=move |ev| {
                                    let val = event_target_value(&ev);
                                    set_rows.update(|rs| if i < rs.len() { rs[i].0 = val; });
                                } />
                                <input value=v.clone() placeholder="Value" spellcheck="false" class="min-w-0 flex-1 rounded-md border border-border bg-background px-2 py-1.5 text-sm focus:border-brand-500 focus:outline-none" on:input=move |ev| {
                                    let val = event_target_value(&ev);
                                    set_rows.update(|rs| if i < rs.len() { rs[i].1 = val; });
                                } />
                                <button type="button" title="Remove header" class="shrink-0 text-text-muted hover:text-red-500" on:click=move |_| set_rows.update(|rs| { if i < rs.len() { rs.remove(i); } })>
                                    <span class="material-symbols-outlined text-[18px]">"delete"</span>
                                </button>
                            </div>
                        }).collect_view()}
                    </div>
                    <div class="mt-3 flex items-center justify-between gap-2">
                        <button type="button" class="flex items-center gap-1 text-xs text-primary hover:underline" on:click=move |_| set_rows.update(|rs| rs.push((String::new(), String::new())))>
                            <span class="material-symbols-outlined text-[16px]">"add"</span>"Add header"
                        </button>
                        <div class="flex gap-2">
                            <button type="button" class="rounded-md border border-border px-3 py-1.5 text-xs hover:bg-black/[0.03] dark:hover:bg-white/[0.03]" on:click=move |_| set_rows.set(vec![("x-client-name".to_string(), "9router".to_string())])>"Reset"</button>
                            // ponytail: Save asal menyimpan overrides via API; static preview -> disabled no-op.
                            <button type="button" disabled=true class="rounded-full bg-[#e56a4a] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#c24a2f] disabled:opacity-50">"Save"</button>
                        </div>
                    </div>
                </div>
            </Show>
        </Card>
    }
}

#[component]
pub fn ProviderDetailPage(#[prop(into, optional)] provider_id: Option<String>) -> impl IntoView {
    // ponytail: route param [id] asal dari vue-router; static preview -> props atau "claude" default.
    let route_id = provider_id.unwrap_or_else(|| "claude".to_string());
    let entry = provider_by_id(&route_id);
    let is_compatible =
        route_id.starts_with("openai-compatible-") || route_id.starts_with("anthropic-compatible-");
    let is_anthropic_compat = route_id.starts_with("anthropic-compatible-");

    let (expanded_custom, _set_expanded_custom) = signal(false);
    let _ = expanded_custom;
    let (round_robin, set_round_robin) = signal(false);
    let (sticky, set_sticky) = signal("1".to_string());
    let (thinking, set_thinking) = signal("auto".to_string());
    let (disabled_models, set_disabled_models) = signal(Vec::<String>::new());
    let (confirm_msg, set_confirm_msg) = signal(String::new());
    let (show_bulk_proxy, set_show_bulk_proxy) = signal(false);

    match entry {
        None if !is_compatible => view! {
            <div class="text-center py-20">
                <p class="text-text-muted">"Provider not found"</p>
                <a href="/dashboard/providers" class="text-primary mt-4 inline-block">"Back to Providers"</a>
            </div>
        }.into_any(),
        _ => {
            let (name, color, text_icon, alias, is_oauth, supports_apikey, no_auth, models): (String, String, String, String, bool, bool, bool, Vec<(&'static str, &'static str)>) = if is_compatible {
                let n = if is_anthropic_compat { "Anthropic Compatible (Prod)" } else { "OpenAI Compatible (Prod)" };
                (n.to_string(), if is_anthropic_compat { "#D97757" } else { "#10A37F" }.to_string(), if is_anthropic_compat { "AC" } else { "OC" }.to_string(), route_id.clone(), false, true, false, Vec::new())
            } else {
                let e = entry.unwrap();
                (e.name.to_string(), e.color.to_string(), e.text_icon.to_string(), e.alias.to_string(), e.oauth, e.apikey, e.no_auth, e.models.to_vec())
            };
            let alias_store = StoredValue::new(alias.clone());
            let dual = !is_compatible && is_oauth && supports_apikey;
            let initial_conns: Vec<Conn> = if no_auth || route_id.is_empty() {
                Vec::new()
            } else {
                preview_conns(is_oauth)
            };
            let (conns, set_conns) = signal(initial_conns);
            let conns_fired = RwSignal::new(false);
            if !no_auth && !route_id.is_empty() {
                let route_for_query = route_id.clone();
                Effect::new(move |_| {
                    if conns_fired.get_untracked() {
                        return;
                    }
                    conns_fired.set(true);
                    // ponytail: codebase tidak punya helper encode URL; pola header_parts memakai leptos::web_sys::js_sys.
                    let filter = serde_json::json!({ "provider": route_for_query }).to_string();
                    let path = format!("/api/connections?filter={}", leptos::web_sys::js_sys::encode_uri_component(&filter));
                    leptos::task::spawn_local(async move {
                        if let Ok(serde_json::Value::Array(items)) = crate::api::get_json(&path).await {
                            set_conns.set(items.iter().enumerate().filter_map(|(i, v)| conn_from_api(v, i)).collect());
                        }
                    });
                });
            }
            if !is_compatible && !alias.is_empty() {
                let alias_for_disabled = alias_store.get_value();
                let disabled_fired = RwSignal::new(false);
                Effect::new(move |_| {
                    if disabled_fired.get_untracked() {
                        return;
                    }
                    disabled_fired.set(true);
                    // ponytail: pola encode yang sama dengan connections di atas (leptos::web_sys::js_sys).
                    let path = format!("/api/models/disabled?providerAlias={}", leptos::web_sys::js_sys::encode_uri_component(&alias_for_disabled));
                    leptos::task::spawn_local(async move {
                        if let Ok(serde_json::Value::Array(items)) = crate::api::get_json(&path).await {
                            set_disabled_models.set(items.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect());
                        }
                    });
                });
            }
            let header_fb = if text_icon.is_empty() { route_id.chars().take(2).collect::<String>().to_uppercase() } else { text_icon.clone() };
            let header_src = super::provider_icon_path(provider_by_id(&route_id).unwrap_or(&super::PREVIEW_PROVIDERS[0]));
            let model_ids: Vec<String> = models.iter().map(|(id, _)| id.to_string()).collect();
            let model_ids_confirm = model_ids.clone();
            let oauth_txt = oauth_label(&route_id);
            let apikey_txt = apikey_label(&route_id);
            let show_web_login = WEB_LOGIN.contains(&route_id.as_str());
            let show_bulk_add = route_id == "codex" || route_id == "grok-cli";
            let show_qoder = route_id == "qoder" || route_id == "qoder-cn";
            let show_cline = route_id == "cline" || route_id == "clinepass";
            let add_btn_label: &'static str = if is_compatible { "Add API Key" } else if route_id == "iflow" { "OAuth" } else { "Add Connection" };
            let levels: Vec<&'static str> = {
                let mut set: Vec<&'static str> = Vec::new();
                for (id, _) in &models {
                    if let Some(lv) = thinking_levels(id) {
                        for l in lv {
                            if !set.contains(&l) {
                                set.push(l);
                            }
                        }
                    }
                }
                if set.is_empty() { Vec::new() } else { let mut v = vec!["auto"]; v.extend(set); v }
            };

            view! {
                <div class="flex min-w-0 flex-col gap-6 px-1 sm:gap-8 sm:px-0">
                    <div class="min-w-0">
                        <a href="/dashboard/providers" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4">
                            <span class="material-symbols-outlined text-lg">"arrow_back"</span>"Back to Providers"
                        </a>
                        <div class="flex min-w-0 items-center gap-3 sm:gap-4">
                            <div class="flex size-12 shrink-0 items-center justify-center rounded-lg" style=format!("background-color:{}15", color)>
                                <ProviderIconImg src=header_src alt=name.clone() size=48 class="max-h-12 max-w-12 rounded-lg object-contain" fallback_text=header_fb fallback_color=color.clone() />
                            </div>
                            <div class="min-w-0">
                                <div class="flex items-center gap-3 flex-wrap">
                                    <h1 class="truncate text-2xl font-semibold tracking-tight sm:text-3xl">{name.clone()}</h1>
                                </div>
                                <p class="text-text-muted">{move || { let n = conns.get().len(); format!("{} connection{}", n, if n == 1 { "" } else { "s" }) }}</p>
                            </div>
                        </div>
                    </div>

                    {is_compatible.then(|| view! {
                        <Card>
                            <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                                <div class="min-w-0">
                                    <h2 class="text-lg font-semibold">{if is_anthropic_compat { "Anthropic Compatible Details" } else { "OpenAI Compatible Details" }}</h2>
                                    <p class="break-all text-sm text-text-muted">
                                        {if is_anthropic_compat { "Messages API" } else { "Chat Completions" }}" · "
                                        {if is_anthropic_compat { "https://api.anthropic.com/v1/messages" } else { "https://api.openai.com/v1/chat/completions" }}
                                    </p>
                                </div>
                                <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
                                    <Btn size=BtnSize::Sm icon="add".to_string() disabled=true class="w-full sm:w-auto">"Add API Key"</Btn>
                                    <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="edit".to_string() disabled=true class="w-full sm:w-auto">"Edit"</Btn>
                                    <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="delete".to_string() disabled=true class="w-full sm:w-auto">"Delete"</Btn>
                                </div>
                            </div>
                        </Card>
                    })}

                    {no_auth.then(|| view! {
                        // ponytail: NoAuthProxyCard shared (L9) belum terpasang; kartu statis setara di sini.
                        <Card>
                            <p class="text-sm text-text-muted">"NoAuth provider — proxy preview (static)."</p>
                        </Card>
                    })}

                    {(!no_auth).then(|| view! {
                        <Card>
                            <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                                <h2 class="text-lg font-semibold">"Connections"</h2>
                                <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:gap-2">
                                    {move || (!conns.get().is_empty()).then(|| view! {
                                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="lan".to_string() on_click=Callback::new(move |_| set_show_bulk_proxy.set(true))>"Apply Proxy"</Btn>
                                    })}
                                    {move || (!conns.get().is_empty()).then(|| view! {
                                        // ponytail: Test One-by-One asal memanggil API test per connection; static preview -> disabled no-op (tidak ada hasil palsu).
                                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="sync".to_string() disabled=true>"Test One-by-One"</Btn>
                                    })}
                                    <div class="flex h-9 flex-wrap items-center gap-2">
                                        <span class="text-[11px] text-text-muted font-medium">"Round Robin"</span>
                                        <ToggleBtn checked=round_robin on_change=Callback::new(move |v: bool| { set_round_robin.set(v); if v && sticky.get().is_empty() { set_sticky.set("1".to_string()); } }) />
                                        {move || round_robin.get().then(|| view! {
                                            <div class="flex items-center gap-1.5">
                                                <span class="text-[11px] text-text-muted">"Sticky:"</span>
                                                <input type="number" min="1" prop:value=move || sticky.get() placeholder="1" class="h-8 w-14 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:border-brand-500/40" on:input=move |ev| set_sticky.set(event_target_value(&ev)) />
                                            </div>
                                        })}
                                    </div>
                                </div>
                            </div>

                            {move || conns.get().is_empty().then(|| view! {
                                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                                    <div class="flex items-center gap-3">
                                        <div class="inline-flex items-center justify-center w-9 h-9 rounded-full bg-primary/10 text-primary shrink-0">
                                            <span class="material-symbols-outlined text-[18px]">{if is_oauth { "lock" } else { "key" }}</span>
                                        </div>
                                        <div class="min-w-0">
                                            <p class="text-sm text-text-muted">"No connections yet"</p>
                                            {dual.then(|| view! { <p class="text-xs text-text-muted">{format!("Choose {} or {}.", oauth_txt, apikey_txt)}</p> })}
                                        </div>
                                    </div>
                                    <div class="flex flex-wrap gap-2">
                                        {dual.then(|| view! {
                                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="lock".to_string() disabled=true>{oauth_txt}</Btn>
                                            <Btn size=BtnSize::Sm icon="key".to_string() disabled=true>{apikey_txt}</Btn>
                                        })}
                                        {(!dual).then(|| view! {
                                            {show_web_login.then(|| view! { <Btn size=BtnSize::Sm variant=BtnVariant::Secondary disabled=true>"Web Login"</Btn> })}
                                            {show_bulk_add.then(|| view! { <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="playlist_add".to_string() disabled=true>"Bulk Add"</Btn> })}
                                            <Btn size=BtnSize::Sm icon="add".to_string() disabled=true>{add_btn_label}</Btn>
                                        })}
                                    </div>
                                </div>
                            })}

                            {move || (!conns.get().is_empty()).then(|| view! {
                                <div class="flex min-w-0 flex-col divide-y divide-black/[0.03] dark:divide-white/[0.03] max-h-[500px] overflow-y-auto pr-1">
                                    {conns.get().into_iter().map(|c| {
                                        let (act, set_act) = signal(c.active);
                                        view! {
                                            <div class="flex min-w-0 items-stretch">
                                                <div class="flex shrink-0 items-start pl-1 pt-3 sm:items-center sm:pl-2 sm:pt-0">
                                                    <input type="checkbox" class="h-4 w-4 rounded border-gray-300 text-primary focus:ring-primary" />
                                                </div>
                                                <div class="flex-1 min-w-0">
                                                    <ConnectionRowView name=c.name.clone() auth_label=if c.auth == "oauth" { "OAuth".to_string() } else { "API Key".to_string() } priority=c.priority active=act is_oauth=c.auth == "oauth" on_toggle=Callback::new(move |v: bool| set_act.set(v)) />
                                                </div>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                                {(!is_compatible).then(|| view! {
                                    <div class="mt-4 grid grid-cols-1 gap-2 sm:flex">
                                        {show_web_login.then(|| view! { <Btn size=BtnSize::Sm variant=BtnVariant::Secondary disabled=true>"Web Login"</Btn> })}
                                        {show_bulk_add.then(|| view! { <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="playlist_add".to_string() disabled=true>"Bulk Add"</Btn> })}
                                        {dual.then(|| view! {
                                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="lock".to_string() disabled=true>{oauth_txt}</Btn>
                                            <Btn size=BtnSize::Sm icon="key".to_string() disabled=true>{apikey_txt}</Btn>
                                        })}
                                        {(!dual).then(|| view! { <Btn size=BtnSize::Sm icon="add".to_string() disabled=true>"Add"</Btn> })}
                                    </div>
                                })}
                            })}
                        </Card>
                    })}

                    <CustomConfigCardView />

                    <Card>
                        <div class="mb-4 flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                            <div class="flex items-center gap-3">
                                <h2 class="flex h-9 items-center text-lg font-semibold">"Available Models"</h2>
                                {(!levels.is_empty()).then(|| view! {
                                    <div class="relative">
                                        // ponytail: Select thinking-mode lokal dipertahankan (pill h-9 khusus) — thinking-save asal memanggil API settings; static preview -> state lokal saja.
                                        <select
                                            title="Appends (level) suffix to copied model names"
                                            class="h-9 cursor-pointer appearance-none rounded-[14px] lg-inset pl-3 pr-8 text-sm text-text-main focus:outline-none"
                                            prop:value=move || thinking.get()
                                            on:change=move |ev| set_thinking.set(event_target_value(&ev))
                                        >
                                            {levels.iter().map(|l| view! { <option value=*l>{format!("Thinking: {}", l.chars().next().map(|c| c.to_uppercase().collect::<String>() + &l[1..]).unwrap_or_else(|| l.to_string()))}</option> }).collect_view()}
                                        </select>
                                        <span aria-hidden="true" class="material-symbols-outlined pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-[18px] text-text-muted">"expand_more"</span>
                                    </div>
                                })}
                            </div>
                            {(!is_compatible).then(|| view! {
                                <div class="flex gap-2">
                                    {(!disabled_models.get().is_empty()).then(|| view! {
                                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="restart_alt".to_string() on_click=Callback::new({
                                            let alias_active_all = alias_store.get_value();
                                            move |_| {
                                                let snapshot = disabled_models.get_untracked();
                                                if snapshot.is_empty() { return; } set_disabled_models.set(Vec::new());
                                                let ids_json = serde_json::to_string(&snapshot).unwrap_or_default();
                                                let path = format!("/api/models/disabled?providerAlias={}&ids={}", leptos::web_sys::js_sys::encode_uri_component(&alias_active_all), leptos::web_sys::js_sys::encode_uri_component(&ids_json));
                                                leptos::task::spawn_local(async move {
                                                    if crate::api::delete_json(&path).await.is_err() {
                                                        set_disabled_models.set(snapshot);
                                                    }
                                                });
                                            }
                                        })>"Active All"</Btn>
                                    })}
                                    {(!model_ids.is_empty()).then(|| view! {
                                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="block".to_string() on_click=Callback::new(move |_| set_confirm_msg.set(format!("Disable all {} model(s)?", model_ids.len())) )>"Disable All"</Btn>
                                    })}
                                </div>
                            })}
                        </div>

                        {is_compatible.then(|| view! {
                            // ponytail: CompatibleModelsSection Vue digabung lokal sederhana (alias/custom kosong di preview).
                            <p class="text-sm text-text-muted">"Custom models and aliases — preview empty."</p>
                        })}

                        {(!is_compatible).then(|| view! {
                            <div class="flex flex-wrap gap-3">
                                {models.iter().filter(|(id, _)| !disabled_models.get().contains(&id.to_string())).map(|(mid, mname)| {
                                    let mid_s = (*mid).to_string();
                                    let full = format!("{}/{}", alias_store.get_value(), mid);
                                    view! {
                                        <ModelRowView
                                            model_id=mid_s.clone()
                                            full_model=full
                                            display_name=(*mname).to_string()
                                            is_free=false
                                            on_disable=Callback::new({
                                                let mid_c = mid_s.clone();
                                                let alias_disable = alias_store.get_value();
                                                move |_| {
                                                    let snapshot = disabled_models.get_untracked();
                                                    set_disabled_models.update(|v: &mut Vec<String>| if !v.contains(&mid_c) { v.push(mid_c.clone()); });
                                                    let mid_post = mid_c.clone();
                                                    let alias_post = alias_disable.clone();
                                                    leptos::task::spawn_local(async move {
                                                        if crate::api::post_json("/api/models/disabled", &serde_json::json!({ "providerAlias": alias_post, "ids": [mid_post] })).await.is_err() {
                                                            set_disabled_models.set(snapshot);
                                                        }
                                                    });
                                                }
                                            })
                                        />
                                    }
                                }).collect_view()}
                                <button type="button" disabled=true class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-primary/40 px-3 py-2 text-xs text-primary transition-colors hover:border-primary hover:bg-primary/5 sm:w-auto disabled:opacity-50">
                                    <span class="material-symbols-outlined text-sm">"add"</span>"Add Model"
                                </button>
                                {show_qoder.then(|| view! {
                                    <button type="button" disabled=true class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed">
                                        <span class="material-symbols-outlined text-sm">"download"</span>"Fetch Qoder Models"
                                    </button>
                                })}
                                {show_cline.then(|| view! {
                                    <button type="button" disabled=true class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed">
                                        <span class="material-symbols-outlined text-sm">"download"</span>"Import from /models"
                                    </button>
                                })}
                                {(!disabled_models.get().is_empty()).then(|| view! {
                                    <div class="w-full mt-2">
                                        <p class="text-xs text-text-muted mb-2">{format!("Disabled models ({}):", disabled_models.get().len())}</p>
                                        <div class="flex flex-wrap gap-2">
                                            {move || disabled_models.get().into_iter().map(|mid| view! {
                                                <button type="button" class="flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-dashed border-black/10 dark:border-white/10 text-xs text-text-muted hover:text-primary hover:border-primary/40 hover:bg-primary/5 transition-colors" title="Restore model" on:click={
                                                    let mid2 = mid.clone();
                                                    let alias_chip = alias_store.get_value();
                                                    move |_| {
                                                        let snapshot = disabled_models.get_untracked();
                                                        set_disabled_models.update(|v: &mut Vec<String>| v.retain(|x| x != &mid2));
                                                        let path = format!("/api/models/disabled?providerAlias={}&id={}", leptos::web_sys::js_sys::encode_uri_component(&alias_chip), leptos::web_sys::js_sys::encode_uri_component(&mid2));
                                                        leptos::task::spawn_local(async move {
                                                            if crate::api::delete_json(&path).await.is_err() {
                                                                set_disabled_models.set(snapshot);
                                                            }
                                                        });
                                                    }
                                                }>
                                                    <span class="material-symbols-outlined text-[13px]">"add"</span>{mid.clone()}
                                                </button>
                                            }).collect_view()}
                                        </div>
                                    </div>
                                })}
                            </div>
                        })}
                    </Card>

                    <Modal open=show_bulk_proxy title=move || format!("Apply Proxy ({} connections)", conns.get().len()) size=ModalSize::Md on_close=Callback::new(move |_| set_show_bulk_proxy.set(false))>
                        <div class="flex flex-col gap-3">
                            <button type="button" disabled=true class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors disabled:opacity-50">
                                <span class="material-symbols-outlined text-text-muted text-[18px]">"sync_alt"</span>
                                <span class="text-sm text-text-main">"One-to-one (rotate)"</span>
                            </button>
                            <button type="button" disabled=true class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors disabled:opacity-50">
                                <span class="material-symbols-outlined text-text-muted text-[18px]">"link_off"</span>
                                <span class="text-sm text-text-main">"None (unbind all)"</span>
                            </button>
                            <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_show_bulk_proxy.set(false))>"Cancel"</Btn>
                        </div>
                    </Modal>

                    <ConfirmModal
                        open=Signal::derive(move || !confirm_msg.get().is_empty())
                        title="Disable All Models".to_string()
                        message=confirm_msg
                        confirm_text="Confirm".to_string()
                        variant=BadgeVariant::Error
                        on_close=Callback::new(move |_| set_confirm_msg.set(String::new()))
                        on_confirm=Callback::new({
                            let alias_confirm = alias_store.get_value();
                            move |_| {
                                let snapshot = disabled_models.get_untracked();
                                set_disabled_models.set(model_ids_confirm.clone());
                                set_confirm_msg.set(String::new());
                                let ids_post = model_ids_confirm.clone();
                                let alias_post = alias_confirm.clone();
                                leptos::task::spawn_local(async move {
                                    if crate::api::post_json("/api/models/disabled", &serde_json::json!({ "providerAlias": alias_post, "ids": ids_post })).await.is_err() {
                                        set_disabled_models.set(snapshot);
                                    }
                                });
                            }
                        })
                    />
                </div>
            }.into_any()
        }
    }
}
