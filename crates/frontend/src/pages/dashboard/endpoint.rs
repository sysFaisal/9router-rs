//! Port statis 1:1 dari `endpoint/EndpointPageClient.vue` + komponennya
//! (`EndpointRow`, `StatusAlert`, `SecurityWarning`, `Tooltip`,
//! `KeyLimitStatus`, `KeyLimitFields`, `KeyAccessControls` digabung lokal).
//!
//! ponytail: daftar kunci dari GET /api/keys nyata dengan fallback PREVIEW_KEYS bila request gagal; create/edit/pause/delete key dan toggle require-api-key kini nyata, tunnel & tailscale tetap no-op visual. Copy-to-clipboard lokal dipertahankan.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{
    provider_icon_src, BadgeVariant, Btn, BtnVariant, Card, ConfirmModal, Modal, Pad,
    SelectInput, TextInput, ToggleBtn,
};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const TUNNEL_BENEFITS: &[(&str, &str, &str)] = &[
    ("public", "Access Anywhere", "Use your API from any network"),
    ("group", "Share Endpoint", "Share URL with team members"),
    ("code", "Use in Cursor/Cline", "Connect AI tools remotely"),
    ("lock", "Encrypted", "End-to-end TLS via Cloudflare"),
];

#[derive(Clone)]
#[allow(dead_code)]
struct KeyDef {
    id: String,
    name: String,
    key: String,
    note: String,
    created: String,
    created_label: String,
    active: bool,
    restricted: bool,
    allow: Vec<String>,
    limit_value: f64,
    limit_used: f64,
    limit_reset: String,
    limit_type: String,
    expires_at: String,
    has_limit: bool,
}

// ponytail: fallback lokal hanya bila GET /api/keys gagal atau bukan array.
fn preview_keys() -> Vec<KeyDef> {
    vec![
        KeyDef {
            id: "preview-key-1".to_string(),
            name: "Default Key".to_string(),
            key: "sk-9road-preview-default-key-0001".to_string(),
            note: "Default preview key".to_string(),
            created: "2026-01-15T00:00:00.000Z".to_string(),
            created_label: "Jan 15, 2026".to_string(),
            active: true,
            restricted: false,
            allow: Vec::new(),
            limit_value: 0.0,
            limit_used: 0.0,
            limit_reset: String::new(),
            limit_type: String::new(),
            expires_at: String::new(),
            has_limit: false,
        },
        KeyDef {
            id: "preview-key-2".to_string(),
            name: "Production Key".to_string(),
            key: "sk-9road-preview-production-key-0002".to_string(),
            note: "Preview only — not a real credential".to_string(),
            created: "2026-02-20T00:00:00.000Z".to_string(),
            created_label: "Feb 20, 2026".to_string(),
            active: true,
            restricted: true,
            allow: vec!["best-coding-combo".to_string()],
            limit_value: 10.0,
            limit_used: 3.2,
            limit_reset: "monthly".to_string(),
            limit_type: "usd".to_string(),
            expires_at: String::new(),
            has_limit: true,
        },
    ]
}

fn created_label_from_iso(iso: &str) -> String {
    // ponytail: label diturunkan dari createdAt ISO apa adanya, tanpa fabrikasi tanggal.
    let date = iso.split('T').next().unwrap_or("");
    let mut parts = date.split('-');
    let _year = parts.next().unwrap_or("");
    let month = parts.next().unwrap_or("");
    let day = parts.next().unwrap_or("");
    let month_name = match month {
        "01" => "Jan",
        "02" => "Feb",
        "03" => "Mar",
        "04" => "Apr",
        "05" => "May",
        "06" => "Jun",
        "07" => "Jul",
        "08" => "Aug",
        "09" => "Sep",
        "10" => "Oct",
        "11" => "Nov",
        "12" => "Dec",
        _ => return String::new(),
    };
    if day.is_empty() {
        String::new()
    } else {
        format!("{} {}, {}", month_name, day.trim_start_matches('0'), _year)
    }
}

fn key_from_api(v: &serde_json::Value) -> Option<KeyDef> {
    let obj = v.as_object()?;
    let text = |field: &str| {
        obj.get(field)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let created = text("createdAt");
    let (restricted, allow) = match obj.get("access") {
        Some(access) if access.is_object() => (
            access["restricted"].as_bool().unwrap_or(false),
            access["allow"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        _ => (false, Vec::new()),
    };
    let (limit_value, limit_reset, limit_type, has_limit) = match obj.get("limit") {
        Some(limit) if limit.is_object() => {
            let value = limit["value"].as_f64().unwrap_or(0.0);
            (
                value,
                limit["reset"].as_str().unwrap_or("never").to_string(),
                limit["type"].as_str().unwrap_or("").to_string(),
                value > 0.0,
            )
        }
        _ => (0.0, String::new(), String::new(), false),
    };
    Some(KeyDef {
        id: text("id"),
        name: text("name"),
        key: text("key"),
        note: text("note"),
        created_label: created_label_from_iso(&created),
        created,
        active: obj["isActive"].as_bool().unwrap_or(false),
        restricted,
        allow,
        limit_value,
        limit_used: 0.0,
        limit_reset,
        limit_type,
        expires_at: text("expiresAt"),
        has_limit,
    })
}

fn mask_key(full: &str) -> String {
    if full.len() <= 10 {
        return full.to_string();
    }
    let start: String = full.chars().take(6).collect();
    let end: String = full.chars().skip(full.len() - 4).collect();
    format!(
        "{}{}{}",
        start,
        "•".repeat(full.len().saturating_sub(10)),
        end
    )
}

fn api_error_message(e: &crate::api::ApiError) -> String {
    match e {
        crate::api::ApiError::Status(_, body) => serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(serde_json::Value::as_str).map(|s| s.to_string()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Tidak dapat terhubung ke server.".to_string()),
        _ => "Tidak dapat terhubung ke server.".to_string(),
    }
}

fn format_amount(value: f64) -> String {
    if value > 0.0 && value.fract() == 0.0 && value <= i64::MAX as f64 {
        (value as i64).to_string()
    } else if value > 0.0 {
        value.to_string()
    } else {
        String::new()
    }
}

fn limit_per(reset: &str) -> &'static str {
    match reset {
        "daily" => "per day",
        "weekly" => "per week",
        "monthly" => "per month",
        _ => "in total",
    }
}

/// Port dari `endpoint/components/SecurityWarning.vue`.
#[component]
#[allow(non_snake_case)]
fn SecurityWarning(
    #[prop(into)] message: String,
    #[prop(into, optional)] action_label: Option<String>,
    #[prop(into, optional)] action_href: Option<String>,
) -> impl IntoView {
    let action = action_label.zip(action_href);
    view! {
        <div class="flex items-center gap-2 px-3 py-2 rounded-lg bg-amber-500/10 border border-amber-500/20 text-amber-600 dark:text-amber-400">
            <span class="material-symbols-outlined text-[16px] shrink-0 mt-0.5">"warning"</span>
            <p class="text-xs flex-1">{message}</p>
            {action.map(|(label, href)| view! {
                <a href=href class="text-xs font-medium underline shrink-0 hover:opacity-80">{label}</a>
            })}
        </div>
    }
}

/// Port dari `endpoint/components/Tooltip.vue`.
#[component]
#[allow(non_snake_case)]
fn EndpointTooltip(#[prop(into)] text: String) -> impl IntoView {
    let aria = text.clone();
    view! {
        <span tabindex="0" role="img" aria-label=move || aria.clone() class="relative group inline-flex items-center rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40">
            <span aria-hidden="true" class="material-symbols-outlined text-[14px] text-text-muted cursor-help">"help"</span>
            <span class="pointer-events-none absolute left-5 top-1/2 -translate-y-1/2 z-50 w-64 rounded-[10px] border border-white/15 bg-neutral-900/90 px-2.5 py-1.5 text-xs text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100 shadow-lg">{text.clone()}</span>
        </span>
    }
}

/// Port dari `endpoint/components/StatusAlert.vue`.
#[component]
#[allow(non_snake_case)]
fn StatusAlert(#[prop(into)] typ: String, #[prop(into)] message: String) -> impl IntoView {
    let cls = match typ.as_str() {
        "success" => "bg-green-500/10 text-green-600 dark:text-green-400",
        "warning" => "bg-yellow-500/10 text-yellow-600 dark:text-yellow-400",
        "info" => "bg-blue-500/10 text-blue-600 dark:text-blue-400",
        _ => "bg-red-500/10 text-red-600 dark:text-red-400",
    };
    let parts: Vec<String> = message
        .split_inclusive(' ')
        .map(|s| s.to_string())
        .collect();
    let _ = parts;
    view! {
        <div class=format!("p-2 rounded text-sm {cls}")>
            {message}
        </div>
    }
}

/// Port dari `endpoint/components/KeyLimitStatus.vue` (varian meter; badge selalu kosong untuk preview ini).
#[component]
#[allow(non_snake_case)]
fn KeyLimitMeter(#[prop(into)] key: KeyDef) -> impl IntoView {
    let has = key.has_limit;
    let pct = if key.limit_value > 0.0 {
        ((key.limit_used / key.limit_value * 100.0).round() as i64).min(100)
    } else {
        0
    };
    let bar = if pct >= 100 {
        "bg-red-500"
    } else if pct >= 80 {
        "bg-amber-500"
    } else {
        "bg-primary"
    };
    let used = format!("${:.2}", key.limit_used);
    let total = format!("${:.2}", key.limit_value);
    view! {
        {has.then(|| view! {
            <div class="flex items-center gap-2 text-xs text-text-muted" title=format!("{} of {} used ({}%)", used, total, pct)>
                <div role="progressbar" aria-label="Usage limit" aria-valuemin="0" aria-valuemax="100" aria-valuenow=pct.to_string() class="h-1.5 w-20 overflow-hidden rounded-full bg-black/5 dark:bg-white/10">
                    <div class=format!("h-full rounded-full {bar}") style=format!("width:{pct}%") />
                </div>
                <span class="tabular-nums">{format!("{} / {}", used, total)}</span>
                <span>"· resets Jan 1, 2027"</span>
            </div>
        })}
        {(!key.limit_reset.is_empty() && has).then(|| view! { <span class="text-xs text-text-muted">{format!("· {}", limit_per(&key.limit_reset))}</span> })}
    }
}

#[component]
#[allow(non_snake_case)]
fn EndpointRowView(
    #[prop(into)] label: String,
    #[prop(into)] url: String,
    #[prop(into)] copy_id: String,
    copied: RwSignal<Option<String>>,
    #[prop(default = false)] primary: bool,
) -> impl IntoView {
    let (readonly_val, _) = signal(url.clone());
    let label_cls = if primary {
        "text-primary"
    } else {
        "text-text-muted"
    };
    let url2 = url.clone();
    let cid = copy_id.clone();
    view! {
        <div class="flex items-center gap-2">
            <span class=format!("flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px] {label_cls}")>{label.clone()}</span>
            <TextInput value=readonly_val class="flex-1 font-mono text-sm" input_class="h-9 py-0" />
            <button type="button" aria-label=format!("Copy {} endpoint URL", label) class="flex size-9 shrink-0 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| copy_local(&url2, copied, &cid)>
                <span class="material-symbols-outlined text-[18px]">{move || if copied.get().as_deref() == Some(copy_id.as_str()) { "check" } else { "content_copy" }}</span>
            </button>
        </div>
    }
}

/// Port dari `endpoint/EndpointPageClient.vue`.
#[component]
#[allow(non_snake_case)]
pub fn EndpointPage() -> impl IntoView {
    // ponytail: preview lokal tampil selama loading; diganti respons /api/keys bila sukses.
    let keys = RwSignal::new(preview_keys());
    let load_keys_inner = move |set: RwSignal<Vec<KeyDef>>| {
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) = crate::api::get_json("/api/keys").await {
                set.set(items.iter().filter_map(key_from_api).collect());
            }
        });
    };
    let load_keys = StoredValue::new(load_keys_inner);
    let keys_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if keys_fired.get_untracked() {
            return;
        }
        keys_fired.set(true);
        load_keys.get_value()(keys);
    });

    let copied = RwSignal::new(None::<String>);
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    let tunnel_url = "https://preview-tunnel.example.com";
    let ts_url = "https://preview-machine.tailnet.ts.net";
    let current_endpoint = "/v1";

    let (require_api_key, set_require_api_key) = signal(true);
    let settings_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if settings_fired.get_untracked() {
            return;
        }
        settings_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/settings").await {
                if let Some(enabled) = v.get("requireApiKey").and_then(serde_json::Value::as_bool) {
                    set_require_api_key.set(enabled);
                }
            }
        });
    });
    let (tunnel_dash, set_tunnel_dash) = signal(false);
    let (show_add, set_show_add) = signal(false);
    let (show_enable_tunnel, set_show_enable_tunnel) = signal(false);
    let (show_disable_tunnel, set_show_disable_tunnel) = signal(false);
    let (show_ts, set_show_ts) = signal(false);
    let (show_disable_ts, set_show_disable_ts) = signal(false);
    let (confirm_open, set_confirm_open) = signal(false);
    let (confirm_title, set_confirm_title) = signal(String::new());
    let (confirm_message, set_confirm_message) = signal(String::new());
    let (confirm_key_id, set_confirm_key_id) = signal(String::new());
    let (confirm_action, set_confirm_action) = signal(String::new());
    let (confirm_active, set_confirm_active) = signal(true);
    let (page_error, set_page_error) = signal(String::new());
    let (edit_open, set_edit_open) = signal(false);
    let (edit_id, set_edit_id) = signal(String::new());
    let (edit_name, set_edit_name) = signal(String::new());
    let (edit_note, set_edit_note) = signal(String::new());
    let (new_name, set_new_name) = signal(String::new());
    let (create_error, set_create_error) = signal(String::new());
    let (edit_error, set_edit_error) = signal(String::new());
    let creating = RwSignal::new(false);
    let saving_edit = RwSignal::new(false);
    let new_limit_type = RwSignal::new("usd".to_string());
    let set_new_limit_type = new_limit_type;
    let new_reset = RwSignal::new("never".to_string());
    let set_new_reset = new_reset;
    let new_amount = RwSignal::new(String::new());
    let set_new_amount = new_amount;
    let new_expires = RwSignal::new(String::new());
    let set_new_expires = new_expires;
    let edit_limit_type = RwSignal::new("usd".to_string());
    let set_edit_limit_type = edit_limit_type;
    let edit_reset = RwSignal::new("never".to_string());
    let set_edit_reset = edit_reset;
    let edit_amount = RwSignal::new(String::new());
    let set_edit_amount = edit_amount;
    let edit_expires = RwSignal::new(String::new());
    let set_edit_expires = edit_expires;
    let (visible, set_visible) = signal(Vec::<String>::new());
    let (tunnel_status, _set_tunnel_status) = signal(None::<(String, String)>);
    let (ts_status, _set_ts_status) = signal(None::<(String, String)>);

    let open_confirm = move |title: &str, message: String, key_id: String, action: &str, was_active: bool| {
        set_page_error.set(String::new());
        set_confirm_title.set(title.to_string());
        set_confirm_message.set(message);
        set_confirm_key_id.set(key_id);
        set_confirm_action.set(action.to_string());
        set_confirm_active.set(was_active);
        set_confirm_open.set(true);
    };

    let keys_view = move || {
        keys.get()
            .into_iter()
            .map(|k| {
            let kid = k.id.clone();
            let kid_for_vis = kid.clone();
            let kid_for_aria = kid.clone();
            let kid_for_title = kid.clone();
            let kid_for_icon = kid.clone();
            let kid_for_toggle = kid.clone();
            let kid_for_visibility = kid.clone();
            let kid_for_resume = kid.clone();
            let kid_for_delete_btn = kid.clone();
            let kid_for_edit = kid.clone();
            let kid_for_copy = kid.clone();
            let kid_for_copied_state = kid.clone();
            let key_text = k.key.clone();
            let key_for_shown = k.key.clone();
            let name_text = k.name.clone();
            let name_for_edit = k.name.clone();
            let name_for_toggle = k.name.clone();
            let name_for_delete = k.name.clone();
            let note_text = k.note.clone();
            let note_for_edit = note_text.clone();
            let limit_type_for_edit = k.limit_type.clone();
            let limit_reset_for_edit = k.limit_reset.clone();
            let limit_value_for_edit = k.limit_value;
            let expires_for_edit = k.expires_at.clone();
            let created_label = k.created_label.clone();
            let allow_text = k.allow.clone();
            let key_meter = k.clone();
            let masked = mask_key(&k.key);
            let shown = {
                let visible = visible;
                let kid_for_shown = kid_for_vis.clone();
                move || {
                    if visible.get().contains(&kid_for_shown) {
                        key_for_shown.clone()
                    } else {
                        masked.clone()
                    }
                }
            };
            let (active_sig, set_act) = signal(k.active);
            view! {
                <div class=format!("group grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-2 py-3.5 border-b border-black/[0.03] dark:border-white/[0.03] last:border-b-0 {}", if k.active { "" } else { "opacity-60" })>
                    <div class="min-w-0">
                        <div class="flex min-w-0 items-center gap-2">
                            <p class="truncate text-sm font-medium">{name_text}</p>
                            {(!k.active).then(|| view! { <span class="rounded-full bg-orange-500/10 px-2 py-0.5 text-[10px] font-medium text-orange-600 dark:text-orange-400">"Paused"</span> })}
                        </div>
                        <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1.5">
                            <code class="min-w-0 break-all font-mono text-xs text-text-muted">{shown}</code>
                            <div class="flex shrink-0 items-center">
                                <button type="button" aria-label=move || if visible.get().contains(&kid_for_aria) { "Hide key" } else { "Show key" } title=move || if visible.get().contains(&kid_for_title) { "Hide key" } else { "Show key" } class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| {
                                    set_visible.update(|v| {
                                        if v.contains(&kid_for_visibility) { v.retain(|x| *x != kid_for_visibility); } else { v.push(kid_for_visibility.clone()); }
                                    });
                                }>
                                    <span class="material-symbols-outlined text-[16px]">{move || if visible.get().contains(&kid_for_icon) { "visibility_off" } else { "visibility" }}</span>
                                </button>
                                <button type="button" aria-label="Copy API key" class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| copy_local(&key_text, copied, &kid_for_copy)>
                                    <span class="material-symbols-outlined text-[16px]">{move || if copied.get().as_deref() == Some(kid_for_copied_state.as_str()) { "check" } else { "content_copy" }}</span>
                                </button>
                            </div>
                        </div>
                        {(!note_text.is_empty()).then(|| view! { <p class="mt-1.5 truncate text-xs text-text-muted" title=note_text.clone()>{note_text.clone()}</p> })}
                    </div>
                    <div class="flex items-center gap-1.5">
                        <button type="button" aria-label=format!("Edit API key {}", name_for_edit) title="Edit key" class="flex size-8 items-center justify-center rounded-full text-text-muted opacity-100 transition-all hover:bg-black/5 hover:text-primary sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 dark:hover:bg-white/5" on:click=move |_| {
                            set_edit_error.set(String::new());
                            set_edit_id.set(kid_for_edit.clone());
                            set_edit_name.set(name_for_edit.clone());
                            set_edit_note.set(note_for_edit.clone());
                            set_edit_limit_type.set(if limit_type_for_edit.trim().is_empty() { "usd".to_string() } else { limit_type_for_edit.clone() });
                            set_edit_reset.set(if limit_reset_for_edit.trim().is_empty() { "never".to_string() } else { limit_reset_for_edit.clone() });
                            set_edit_amount.set(format_amount(limit_value_for_edit));
                            set_edit_expires.set(expires_for_edit.clone());
                            set_edit_open.set(true);
                        }>
                            <span class="material-symbols-outlined text-[18px]">"edit"</span>
                        </button>
                        // ponytail: pause lewat confirm kini nyata; resume langsung PUT isActive.
                        <ToggleBtn checked=active_sig small=true title=if active_sig.get() { "Pause key".to_string() } else { "Resume key".to_string() } on_change=Callback::new(move |v: bool| {
                            let was_active = active_sig.get_untracked();
                            if was_active && !v {
                                set_act.set(true);
                                open_confirm("Pause API Key", format!("Pause API key \"{}\"?\n\nThis key will stop working immediately but can be resumed later.", name_for_toggle), kid_for_toggle.clone(), "pause", was_active);
                            } else if !was_active && v {
                                set_act.set(true);
                                let key_id = kid_for_resume.clone();
                                leptos::task::spawn_local(async move {
                                    if crate::api::put_json(&format!("/api/keys/{key_id}"), &serde_json::json!({"isActive": true})).await.is_err() {
                                        set_act.set(false);
                                        set_page_error.set(api_error_message(&crate::api::ApiError::Network(String::new())));
                                        load_keys.get_value()(keys);
                                    } else {
                                        load_keys.get_value()(keys);
                                    }
                                });
                            }
                        }) />
                        <button type="button" aria-label=format!("Delete API key {}", name_for_delete) class="flex size-8 items-center justify-center rounded-full text-red-500 opacity-100 transition-all hover:bg-red-500/10 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100" on:click=move |_| {
                            open_confirm("Delete API Key", "Delete this API key?".to_string(), kid_for_delete_btn.clone(), "delete", active_sig.get_untracked());
                        }>
                            <span class="material-symbols-outlined text-[18px]">"delete"</span>
                        </button>
                    </div>
                    <div class="col-span-2 flex flex-wrap items-center gap-x-4 gap-y-1.5">
                        <span class="text-xs text-text-muted">"Created "{created_label}</span>
                        <KeyLimitMeter key=key_meter />
                        <span class="inline-flex items-center gap-1 text-xs text-text-muted">
                            <span class="material-symbols-outlined text-[14px]">"lock"</span>
                            {if k.restricted { "Restricted" } else { "Full access" }}
                            {(!allow_text.is_empty()).then(|| view! { <span>{format!(" · {}", allow_text.join(", "))}</span> })}
                        </span>
                    </div>
                </div>
            }
            })
            .collect_view()
    };

    let handle_create = Callback::new(move |_| {
        if creating.get_untracked() {
            return;
        }
        creating.set(true);
        set_create_error.set(String::new());
        let amount = new_amount.get_untracked().trim().parse::<f64>().unwrap_or(0.0);
        let expires = new_expires.get_untracked();
        let body = serde_json::json!({
            "name": new_name.get_untracked(),
            "limits": {
                "limit": if amount > 0.0 {
                    serde_json::json!({"type": new_limit_type.get_untracked(), "value": amount, "reset": new_reset.get_untracked()})
                } else {
                    serde_json::Value::Null
                },
                "expiresAt": if expires.trim().is_empty() { serde_json::Value::Null } else { serde_json::Value::String(expires) },
            }
        });
        leptos::task::spawn_local(async move {
            let result = crate::api::post_json("/api/keys", &body).await;
            creating.set(false);
            match result {
                Ok(_) => {
                    set_show_add.set(false);
                    set_new_name.set(String::new());
                    set_new_limit_type.set("usd".to_string());
                    set_new_reset.set("never".to_string());
                    set_new_amount.set(String::new());
                    set_new_expires.set(String::new());
                    load_keys.get_value()(keys);
                }
                Err(e) => set_create_error.set(api_error_message(&e)),
            }
        });
    });

    let handle_save_edit = Callback::new(move |_| {
        if saving_edit.get_untracked() {
            return;
        }
        let id_for_put = edit_id.get_untracked();
        if id_for_put.trim().is_empty() {
            return;
        }
        saving_edit.set(true);
        set_edit_error.set(String::new());
        let amount = edit_amount.get_untracked().trim().parse::<f64>().unwrap_or(0.0);
        let note = edit_note.get_untracked();
        let expires = edit_expires.get_untracked();
        let body = serde_json::json!({
            "name": edit_name.get_untracked(),
            "note": if note.trim().is_empty() { serde_json::Value::Null } else { serde_json::Value::String(note) },
            "limit": if amount > 0.0 {
                serde_json::json!({"type": edit_limit_type.get_untracked(), "value": amount, "reset": edit_reset.get_untracked()})
            } else {
                serde_json::Value::Null
            },
            "expiresAt": if expires.trim().is_empty() { serde_json::Value::Null } else { serde_json::Value::String(expires) },
        });
        leptos::task::spawn_local(async move {
            let result = crate::api::put_json(&format!("/api/keys/{id_for_put}"), &body).await;
            saving_edit.set(false);
            match result {
                Ok(_) => {
                    set_edit_open.set(false);
                    load_keys.get_value()(keys);
                }
                Err(e) => set_edit_error.set(api_error_message(&e)),
            }
        });
    });

    let handle_confirm = Callback::new(move |_| {
        let key_id = confirm_key_id.get_untracked();
        let action = confirm_action.get_untracked();
        let was_active = confirm_active.get_untracked();
        let build_error = |e: &crate::api::ApiError| api_error_message(e);
        if action == "pause" {
            leptos::task::spawn_local(async move {
                let result = crate::api::put_json(&format!("/api/keys/{key_id}"), &serde_json::json!({"isActive": false})).await;
                set_confirm_open.set(false);
                match result {
                    Ok(_) => load_keys.get_value()(keys),
                    Err(e) => {
                        set_page_error.set(build_error(&e));
                        let _ = was_active;
                    }
                }
            });
        } else if action == "delete" {
            leptos::task::spawn_local(async move {
                let result = crate::api::delete_json(&format!("/api/keys/{key_id}")).await;
                set_confirm_open.set(false);
                match result {
                    Ok(_) => load_keys.get_value()(keys),
                    Err(e) => {
                        set_page_error.set(build_error(&e));
                        let _ = was_active;
                    }
                }
            });
        } else {
            set_confirm_open.set(false);
        }
    });

    view! {
        <div class="flex flex-col gap-8">
            <Card pad=Pad::Md class="lg-pane">
                <h2 class="text-lg font-semibold mb-4 flex items-center gap-2">
                    <span class="material-symbols-outlined text-primary">"api"</span>"API Endpoint"
                </h2>
                <div class="flex flex-col gap-2.5">
                    <EndpointRowView label="Local".to_string() url=current_endpoint.to_string() copy_id="local_url".to_string() copied=copied />
                    <div class="flex items-center gap-2">
                        <span class="flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px] text-primary">"Tunnel"</span>
                        <EndpointReadonly url=format!("{tunnel_url}/v1") label="Tunnel endpoint URL".to_string() copy_id="tunnel_url".to_string() copied=copied />
                        <button type="button" class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10" title="Disable Tunnel" aria-label="Disable tunnel" on:click=move |_| set_show_disable_tunnel.set(true)>
                            <span class="material-symbols-outlined text-[18px]">"power_settings_new"</span>
                        </button>
                    </div>
                    <div class="flex items-center gap-2">
                        <span class="flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px] text-text-muted">"Tailscale"</span>
                        // ponytail: enable tailscale asal membuka modal connect/API — slice statis hanya membuka modal preview lokal.
                        <Btn icon="vpn_lock".to_string() class="lg-btn-compact bg-linear-to-r from-indigo-500 to-purple-500 hover:from-indigo-600 hover:to-purple-600 text-white!".to_string() on_click=Callback::new(move |_| set_show_ts.set(true))>"Enable"</Btn>
                    </div>
                </div>
                <div class="mt-4 flex flex-col gap-2">
                    <SecurityWarning message="Require login is disabled — anyone can access your dashboard via tunnel.".to_string() action_label="Enable".to_string() action_href="/dashboard/profile".to_string() />
                </div>
                <div class="mt-4 pt-4 border-t border-border flex items-center gap-3">
                    // ponytail: toggle tunnelDashboardAccess hanya visual lokal, tidak ada PATCH.
                    <ToggleBtn checked=tunnel_dash on_change=Callback::new(move |v: bool| set_tunnel_dash.set(v)) />
                    <div class="flex items-center gap-1.5">
                        <p class="font-medium text-sm">"Allow dashboard access via tunnel"</p>
                        <EndpointTooltip text="When enabled, the dashboard can be accessed through your tunnel or Tailscale URL (login still required). When disabled, dashboard access via tunnel/Tailscale is completely blocked.".to_string() />
                    </div>
                </div>
                <div class="mt-4 flex flex-col gap-2">
                    {TUNNEL_BENEFITS.iter().map(|(icon, title, desc)| view! {
                        <div class="flex items-center gap-2 text-sm">
                            <span class="material-symbols-outlined text-primary text-[18px]">{*icon}</span>
                            <span class="font-medium">{*title}</span>
                            <span class="text-text-muted">"- "{*desc}</span>
                        </div>
                    }).collect_view()}
                </div>
                {tunnel_status.get().map(|(t, m)| view! { <StatusAlert typ=t message=m /> })}
                {ts_status.get().map(|(t, m)| view! { <StatusAlert typ=t message=m /> })}
            </Card>

            <Card pad=Pad::Md class="lg-pane">
                <div class="flex items-center justify-between mb-4">
                    <h2 class="text-lg font-semibold flex items-center gap-2">
                        <span class="material-symbols-outlined text-primary">"vpn_key"</span>"API Keys"
                    </h2>
                    <Btn icon="add".to_string() on_click=Callback::new(move |_| set_show_add.set(true))>"Create Key"</Btn>
                </div>
                <div id="require-api-key" class="flex items-center justify-between pb-4 mb-4 border-b border-border">
                    <div>
                        <p class="font-medium">"Require API key"</p>
                        <p class="text-sm text-text-muted">"Requests without a valid key will be rejected"</p>
                    </div>
                    // ponytail: toggle requireApiKey kini nyata via PUT /api/settings; gagal rollback.
                    <ToggleBtn checked=require_api_key on_change=Callback::new(move |v: bool| {
                        let prev = require_api_key.get_untracked();
                        set_require_api_key.set(v);
                        leptos::task::spawn_local(async move {
                            if crate::api::put_json("/api/settings", &serde_json::json!({"requireApiKey": v})).await.is_err() {
                                set_require_api_key.set(prev);
                            }
                        });
                    }) />
                </div>
                {(!require_api_key.get()).then(|| view! {
                    <div class="mb-4 -mt-2">
                        <SecurityWarning message="Endpoint is exposed without an API key.".to_string() />
                    </div>
                })}
                {move || {
                    let msg = page_error.get();
                    (!msg.trim().is_empty()).then(|| view! {
                        <p role="alert" class="mb-3 rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{msg}</p>
                    })
                }}
                <div class="flex flex-col">{keys_view}</div>
            </Card>

            <Modal open=show_add title="Create API Key".to_string() on_close=Callback::new(move |_| set_show_add.set(false))>
                <div class="flex flex-col gap-4">
                    <TextInput value=new_name label="Key Name".to_string() placeholder="Production Key".to_string() on_input=Callback::new(move |v: String| set_new_name.set(v)) />
                    <KeyLimitFieldsLocal limit_type=new_limit_type reset=new_reset amount=new_amount expires=new_expires />
                    {move || {
                        let msg = create_error.get();
                        (!msg.trim().is_empty()).then(|| view! { <p role="alert" class="text-xs text-red-500">{msg}</p> })
                    }}
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_add.set(false))>"Cancel"</Btn>
                        // ponytail: Create kini nyata via POST /api/keys; tanpa machineId client.
                        <Btn disabled=move || new_name.get().trim().is_empty() || creating.get() on_click=handle_create>"Create"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=edit_open title="Edit API Key".to_string() on_close=Callback::new(move |_| set_edit_open.set(false))>
                <div class="flex flex-col gap-4">
                    <TextInput value=edit_name label="Key Name".to_string() on_input=Callback::new(move |v: String| set_edit_name.set(v)) />
                    <TextInput value=edit_note label="Note".to_string() on_input=Callback::new(move |v: String| set_edit_note.set(v)) />
                    <KeyLimitFieldsLocal limit_type=edit_limit_type reset=edit_reset amount=edit_amount expires=edit_expires />
                    {move || {
                        let msg = edit_error.get();
                        (!msg.trim().is_empty()).then(|| view! { <p role="alert" class="text-xs text-red-500">{msg}</p> })
                    }}
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_edit_open.set(false))>"Cancel"</Btn>
                        // ponytail: Save edit kini nyata via PUT /api/keys/{id} top-level limit/expiresAt.
                        <Btn disabled=move || edit_name.get().trim().is_empty() || saving_edit.get() on_click=handle_save_edit>"Save"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_enable_tunnel title="Enable Tunnel".to_string() on_close=Callback::new(move |_| set_show_enable_tunnel.set(false))>
                <div class="flex flex-col gap-4">
                    <p class="text-sm text-text-muted">"Cloudflare Tunnel connects your local 9Router to the internet."</p>
                    <div class="flex flex-col gap-2">
                        {TUNNEL_BENEFITS.iter().map(|(icon, title, desc)| view! {
                            <div class="flex items-center gap-2 text-sm">
                                <span class="material-symbols-outlined text-primary text-[18px]">{*icon}</span>
                                <span class="font-medium">{*title}</span>
                                <span class="text-text-muted">{*desc}</span>
                            </div>
                        }).collect_view()}
                    </div>
                    <div class="flex gap-2 justify-end">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_enable_tunnel.set(false))>"Cancel"</Btn>
                        // ponytail: enable tunnel asal memanggil API Cloudflare — disabled/no-op di slice statis.
                        <Btn disabled=true>"Enable"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_disable_tunnel title="Disable Tunnel".to_string() on_close=Callback::new(move |_| set_show_disable_tunnel.set(false))>
                <p class="text-text-muted">"Disable the Cloudflare Tunnel? The public endpoint will stop responding."</p>
                <div class="flex items-center justify-end gap-3 pt-4">
                    <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_disable_tunnel.set(false))>"Cancel"</Btn>
                    // ponytail: disable tunnel asal memanggil API — no-op statis (tunnel preview tetap ditampilkan).
                    <Btn variant=BtnVariant::Danger on_click=Callback::new(move |_| set_show_disable_tunnel.set(false))>"Disable"</Btn>
                </div>
            </Modal>

            <Modal open=show_ts title="Tailscale".to_string() on_close=Callback::new(move |_| set_show_ts.set(false))>
                <div class="flex flex-col gap-4">
                    <p class="text-sm text-text-muted">"Connect this machine to your tailnet to expose the endpoint privately."</p>
                    <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">{ts_url}</code>
                    <div class="flex gap-2 justify-end">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_ts.set(false))>"Cancel"</Btn>
                        // ponytail: connect/install tailscale asal menjalankan perintah lokal/API — disabled/no-op.
                        <Btn disabled=true>"Connect"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=show_disable_ts title="Disable Tailscale".to_string() on_close=Callback::new(move |_| set_show_disable_ts.set(false))>
                <p class="text-text-muted">"Disable Tailscale? The tailnet endpoint will stop responding."</p>
                <div class="flex items-center justify-end gap-3 pt-4">
                    <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_disable_ts.set(false))>"Cancel"</Btn>
                    <Btn variant=BtnVariant::Danger on_click=Callback::new(move |_| set_show_disable_ts.set(false))>"Disable"</Btn>
                </div>
            </Modal>

            // ponytail: confirm pause/delete kini nyata via PUT/DELETE /api/keys.
            <ConfirmModal open=confirm_open title=move || confirm_title.get() message=move || confirm_message.get() confirm_text="Confirm".to_string() variant=BadgeVariant::Error on_close=Callback::new(move |_| set_confirm_open.set(false)) on_confirm=handle_confirm />
            <span class="sr-only">{move || copied.get().clone().unwrap_or_default()}</span>
            <span class="sr-only">{move || provider_icon_src("")}</span>
        </div>
    }
}

#[component]
#[allow(non_snake_case)]
fn EndpointReadonly(
    #[prop(into)] url: String,
    #[prop(into)] label: String,
    #[prop(into)] copy_id: String,
    copied: RwSignal<Option<String>>,
) -> impl IntoView {
    let (v, _) = signal(url.clone());
    let url2 = url.clone();
    let copy_id_v = copy_id.clone();
    view! {
        <span class="contents">
            <TextInput value=v class="flex-1 font-mono text-sm" input_class="h-9 py-0" />
            <button type="button" aria-label=format!("Copy {}", label) class="flex size-9 shrink-0 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| copy_local(&url2, copied, &copy_id)>
                <span class="material-symbols-outlined text-[18px]">{move || if copied.get().as_deref() == Some(copy_id_v.as_str()) { "check" } else { "content_copy" }}</span>
            </button>
        </span>
    }
}

/// Port ringkas dari `endpoint/components/KeyLimitFields.vue` + `KeyAccessControls.vue` lokal.
#[component]
#[allow(non_snake_case)]
fn KeyLimitFieldsLocal(
    limit_type: RwSignal<String>,
    reset: RwSignal<String>,
    amount: RwSignal<String>,
    expires: RwSignal<String>,
) -> impl IntoView {
    let set_limit_type = limit_type;
    let set_reset = reset;
    let set_amount = amount;
    let set_expires = expires;
    view! {
        <div class="flex flex-col gap-3">
            <div class="grid grid-cols-2 gap-3">
                <SelectInput value=limit_type label="Limit type".to_string() options=vec![("usd".to_string(), "USD ($)".to_string()), ("tokens".to_string(), "Tokens".to_string())] on_change=Callback::new(move |v: String| set_limit_type.set(v)) />
                <SelectInput value=reset label="Reset".to_string() options=vec![("never".to_string(), "Never".to_string()), ("daily".to_string(), "Daily".to_string()), ("weekly".to_string(), "Weekly".to_string()), ("monthly".to_string(), "Monthly".to_string())] on_change=Callback::new(move |v: String| set_reset.set(v)) />
            </div>
            <TextInput value=amount input_type="number".to_string() placeholder="0 = no limit".to_string() on_input=Callback::new(move |v: String| set_amount.set(v)) />
            <TextInput value=expires input_type="date".to_string() label="Expires".to_string() on_input=Callback::new(move |v: String| set_expires.set(v)) />
            <span class="text-xs text-text-muted">{move || format!("Limit: {} · {} · {}", limit_type.get(), reset.get(), if amount.get().is_empty() { "no limit".to_string() } else { amount.get() })}</span>
        </div>
    }
}
