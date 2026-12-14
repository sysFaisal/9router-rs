//! Port statis 1:1 dari `endpoint/EndpointPageClient.vue` + komponennya
//! (`EndpointRow`, `StatusAlert`, `SecurityWarning`, `Tooltip`,
//! `KeyLimitStatus`, `KeyLimitFields`, `KeyAccessControls` digabung lokal).
//!
//! ponytail: semua fetch origin (keys/settings/tunnel/tailscale/ping) diganti
//! state preview lokal; create/edit/delete/pause key, toggle require-api-key,
//! enable/disable tunnel & tailscale dibuat no-op visual (tidak sukses palsu,
//! tidak ada fetch/polling). Copy-to-clipboard lokal dipertahankan.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{
    provider_icon_src, BadgeVariant, Btn, BtnSize, BtnVariant, Card, ConfirmModal, Modal,
    ModalSize, Pad, SelectInput, TextInput, ToggleBtn,
};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const TUNNEL_BENEFITS: &[(&str, &str, &str)] = &[
    ("public", "Access Anywhere", "Use your API from any network"),
    ("group", "Share Endpoint", "Share URL with team members"),
    ("code", "Use in Cursor/Cline", "Connect AI tools remotely"),
    ("lock", "Encrypted", "End-to-end TLS via Cloudflare"),
];

#[derive(Clone)]
struct KeyDef {
    id: &'static str,
    name: &'static str,
    key: &'static str,
    note: &'static str,
    created: &'static str,
    created_label: &'static str,
    active: bool,
    restricted: bool,
    allow: &'static [&'static str],
    limit_value: f64,
    limit_used: f64,
    limit_reset: &'static str,
    has_limit: bool,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_KEYS: &[KeyDef] = &[
    KeyDef {
        id: "preview-key-1",
        name: "Default Key",
        key: "sk-9road-preview-default-key-0001",
        note: "Default preview key",
        created: "2026-01-15T00:00:00.000Z",
        created_label: "Jan 15, 2026",
        active: true,
        restricted: false,
        allow: &[],
        limit_value: 0.0,
        limit_used: 0.0,
        limit_reset: "",
        has_limit: false,
    },
    KeyDef {
        id: "preview-key-2",
        name: "Production Key",
        key: "sk-9road-preview-production-key-0002",
        note: "Preview only — not a real credential",
        created: "2026-02-20T00:00:00.000Z",
        created_label: "Feb 20, 2026",
        active: true,
        restricted: true,
        allow: &["best-coding-combo"],
        limit_value: 10.0,
        limit_used: 3.2,
        limit_reset: "monthly",
        has_limit: true,
    },
];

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
        {(!key.limit_reset.is_empty() && has).then(|| view! { <span class="text-xs text-text-muted">{format!("· {}", limit_per(key.limit_reset))}</span> })}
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
    let copied = RwSignal::new(None::<String>);
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    let tunnel_url = "https://preview-tunnel.example.com";
    let ts_url = "https://preview-machine.tailnet.ts.net";
    let current_endpoint = "/v1";

    let (require_api_key, set_require_api_key) = signal(true);
    let (tunnel_dash, set_tunnel_dash) = signal(false);
    let (show_add, set_show_add) = signal(false);
    let (show_enable_tunnel, set_show_enable_tunnel) = signal(false);
    let (show_disable_tunnel, set_show_disable_tunnel) = signal(false);
    let (show_ts, set_show_ts) = signal(false);
    let (show_disable_ts, set_show_disable_ts) = signal(false);
    let (confirm_open, set_confirm_open) = signal(false);
    let (confirm_title, set_confirm_title) = signal(String::new());
    let (confirm_message, set_confirm_message) = signal(String::new());
    let (edit_open, set_edit_open) = signal(false);
    let (edit_name, set_edit_name) = signal(String::new());
    let (edit_note, set_edit_note) = signal(String::new());
    let (new_name, set_new_name) = signal(String::new());
    let (visible, set_visible) = signal(Vec::<&'static str>::new());
    let (tunnel_status, set_tunnel_status) = signal(None::<(String, String)>);
    let (ts_status, set_ts_status) = signal(None::<(String, String)>);

    let open_confirm = move |title: &str, message: String| {
        set_confirm_title.set(title.to_string());
        set_confirm_message.set(message);
        set_confirm_open.set(true);
    };

    let keys_view = PREVIEW_KEYS
        .iter()
        .map(|k| {
            let k = k.clone();
            let kid = k.id;
            let is_vis = move || visible.get().contains(&kid);
            let masked = mask_key(k.key);
            let shown = move || if is_vis() { k.key.to_string() } else { masked.clone() };
            let (active_sig, _set_act) = signal(k.active);
            view! {
                <div class=format!("group grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-2 py-3.5 border-b border-black/[0.03] dark:border-white/[0.03] last:border-b-0 {}", if k.active { "" } else { "opacity-60" })>
                    <div class="min-w-0">
                        <div class="flex min-w-0 items-center gap-2">
                            <p class="truncate text-sm font-medium">{k.name}</p>
                            {(!k.active).then(|| view! { <span class="rounded-full bg-orange-500/10 px-2 py-0.5 text-[10px] font-medium text-orange-600 dark:text-orange-400">"Paused"</span> })}
                        </div>
                        <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1.5">
                            <code class="min-w-0 break-all font-mono text-xs text-text-muted">{shown}</code>
                            <div class="flex shrink-0 items-center">
                                <button type="button" aria-label=move || if is_vis() { "Hide key" } else { "Show key" } title=move || if is_vis() { "Hide key" } else { "Show key" } class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| {
                                    set_visible.update(|v| {
                                        if v.contains(&kid) { v.retain(|x| *x != kid); } else { v.push(kid); }
                                    });
                                }>
                                    <span class="material-symbols-outlined text-[16px]">{move || if is_vis() { "visibility_off" } else { "visibility" }}</span>
                                </button>
                                <button type="button" aria-label="Copy API key" class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" on:click=move |_| copy_local(k.key, copied, kid)>
                                    <span class="material-symbols-outlined text-[16px]">{move || if copied.get().as_deref() == Some(kid) { "check" } else { "content_copy" }}</span>
                                </button>
                            </div>
                        </div>
                        {(!k.note.is_empty()).then(|| view! { <p class="mt-1.5 truncate text-xs text-text-muted" title=k.note>{k.note}</p> })}
                    </div>
                    <div class="flex items-center gap-1.5">
                        <button type="button" aria-label=format!("Edit API key {}", k.name) title="Edit key" class="flex size-8 items-center justify-center rounded-full text-text-muted opacity-100 transition-all hover:bg-black/5 hover:text-primary sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 dark:hover:bg-white/5" on:click=move |_| {
                            set_edit_name.set(k.name.to_string());
                            set_edit_note.set(k.note.to_string());
                            set_edit_open.set(true);
                        }>
                            <span class="material-symbols-outlined text-[18px]">"edit"</span>
                        </button>
                        // ponytail: pause/resume key asal memanggil API — toggle hanya visual lokal, tanpa fetch/sukses palsu.
                        <ToggleBtn checked=active_sig small=true title=if active_sig.get() { "Pause key".to_string() } else { "Resume key".to_string() } on_change=Callback::new(move |v: bool| {
                            if active_sig.get() && !v {
                                open_confirm("Pause API Key", format!("Pause API key \"{}\"?\n\nThis key will stop working immediately but can be resumed later.", k.name));
                            }
                        }) />
                        <button type="button" aria-label=format!("Delete API key {}", k.name) class="flex size-8 items-center justify-center rounded-full text-red-500 opacity-100 transition-all hover:bg-red-500/10 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100" on:click=move |_| {
                            open_confirm("Delete API Key", "Delete this API key?".to_string());
                        }>
                            <span class="material-symbols-outlined text-[18px]">"delete"</span>
                        </button>
                    </div>
                    <div class="col-span-2 flex flex-wrap items-center gap-x-4 gap-y-1.5">
                        <span class="text-xs text-text-muted">"Created "{k.created_label}</span>
                        <KeyLimitMeter key=k.clone() />
                        <span class="inline-flex items-center gap-1 text-xs text-text-muted">
                            <span class="material-symbols-outlined text-[14px]">"lock"</span>
                            {if k.restricted { "Restricted" } else { "Full access" }}
                            {(!k.allow.is_empty()).then(|| view! { <span>{format!(" · {}", k.allow.join(", "))}</span> })}
                        </span>
                    </div>
                </div>
            }
        })
        .collect_view();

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
                    // ponytail: toggle requireApiKey hanya visual lokal, tidak ada PATCH.
                    <ToggleBtn checked=require_api_key on_change=Callback::new(move |v: bool| set_require_api_key.set(v)) />
                </div>
                {(!require_api_key.get()).then(|| view! {
                    <div class="mb-4 -mt-2">
                        <SecurityWarning message="Endpoint is exposed without an API key.".to_string() />
                    </div>
                })}
                <div class="flex flex-col">{keys_view}</div>
            </Card>

            <Modal open=show_add title="Create API Key".to_string() on_close=Callback::new(move |_| set_show_add.set(false))>
                <div class="flex flex-col gap-4">
                    <TextInput value=new_name label="Key Name".to_string() placeholder="Production Key".to_string() on_input=Callback::new(move |v: String| set_new_name.set(v)) />
                    <KeyLimitFieldsLocal />
                    <p class="text-xs text-text-muted">"Static preview: creating a key does not contact the server and does not create a credential."</p>
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_add.set(false))>"Cancel"</Btn>
                        // ponytail: create key asal memanggil API — validasi lokal saja, modal ditutup tanpa credential palsu.
                        <Btn disabled=move || new_name.get().trim().is_empty() on_click=Callback::new(move |_| set_show_add.set(false))>"Create"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=edit_open title="Edit API Key".to_string() on_close=Callback::new(move |_| set_edit_open.set(false))>
                <div class="flex flex-col gap-4">
                    <TextInput value=edit_name label="Key Name".to_string() on_input=Callback::new(move |v: String| set_edit_name.set(v)) />
                    <TextInput value=edit_note label="Note".to_string() on_input=Callback::new(move |v: String| set_edit_note.set(v)) />
                    <KeyLimitFieldsLocal />
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_edit_open.set(false))>"Cancel"</Btn>
                        // ponytail: save edit asal memanggil API — modal ditutup tanpa fetch.
                        <Btn disabled=move || edit_name.get().trim().is_empty() on_click=Callback::new(move |_| set_edit_open.set(false))>"Save"</Btn>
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

            <ConfirmModal open=confirm_open title=move || confirm_title.get() message=move || confirm_message.get() confirm_text="Confirm".to_string() variant=BadgeVariant::Error on_close=Callback::new(move |_| set_confirm_open.set(false)) on_confirm=Callback::new(move |_| {
                // ponytail: delete/pause key non-operasional — tidak ada fetch, daftar preview tidak diubah.
                set_confirm_open.set(false);
            }) />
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
fn KeyLimitFieldsLocal() -> impl IntoView {
    let (limit_type, set_limit_type) = signal("usd".to_string());
    let (reset, set_reset) = signal("never".to_string());
    let (amount, set_amount) = signal(String::new());
    let (expires, set_expires) = signal(String::new());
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
