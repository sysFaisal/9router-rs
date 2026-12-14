//! Port statis dari `quota/page.vue` + `usage/components/ProviderLimits/*`
//! (`index.vue`, `QuotaTable.vue`, `utils.vue`, `UsageCredentialModal.vue` digabung lokal).
//!
//! ponytail: visibility codex kini GET+PUT nyata dengan rollback; auto-ping tetap lokal.
//! Auto-refresh polling + quota/settings tetap no-op lokal; countdown statis tanpa interval. Semua aksi
//! server (refresh/edit/delete/toggle/reset/bulk/save auto-ping,
//! credential save) no-op lokal tanpa fetch dan tanpa sukses palsu. Tooltip shared
//! dipakai `title` attr lokal. EditConnectionModal/AutoPingScheduleModal shared belum
//! terport — Modal placeholder lokal non-operasional di file ini. Waktu reset disimpan
//! sebagai jam-sejak-sekarang (f64) menggantikan ISO string asal.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{
    provider_icon_src, Btn, BtnSize, BtnVariant, Card, ConfirmModal, Modal, Pad, ProviderIconImg,
    TextInput, ToggleBtn,
};

const AI_PROVIDER_NAMES: &[(&str, &str)] = &[
    ("claude", "Claude"),
    ("codex", "Codex"),
    ("gemini", "Gemini"),
    ("kiro", "Kiro"),
    ("opendesign-go", "OpenDesign Go"),
];

const ACCOUNT_FILTER_OPTIONS: &[(&str, &str)] = &[
    ("all", "All accounts"),
    ("active", "Active"),
    ("inactive", "Turned off"),
];
const QUOTA_SORT_OPTIONS: &[(&str, &str)] = &[
    ("default", "Default quota order"),
    ("remaining-asc", "% quota: low to high"),
    ("remaining-desc", "% quota: high to low"),
];
const ACCOUNT_PAGE_SIZE_OPTIONS: &[i64] = &[10, 20, 50, 100];
const CONNECTIONS_PAGE_SIZE: i64 = 20;

#[derive(Clone)]
struct QuotaRow {
    name: String,
    used: f64,
    total: f64,
    remaining_pct: Option<f64>,
    reset_hours: Option<f64>,
    unit: String,
}

impl QuotaRow {
    fn remaining(&self) -> i64 {
        if let Some(r) = self.remaining_pct {
            return r.round().max(0.0) as i64;
        }
        if self.total == 0.0 {
            return 0;
        }
        if self.used <= 0.0 {
            return 100;
        }
        if self.used >= self.total {
            return 0;
        }
        (((self.total - self.used) / self.total) * 100.0).round() as i64
    }
    fn colors(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        let r = self.remaining();
        if r > 70 {
            ("text-green-600 dark:text-green-400", "bg-green-500", "bg-green-500/10", "🟢")
        } else if r >= 30 {
            ("text-yellow-600 dark:text-yellow-400", "bg-yellow-500", "bg-yellow-500/10", "🟡")
        } else {
            ("text-red-600 dark:text-red-400", "bg-red-500", "bg-red-500/10", "🔴")
        }
    }
}

#[derive(Clone)]
struct Conn {
    id: String,
    provider: String,
    name: String,
    email: String,
    auth_type: String,
    is_active: bool,
    quotas: Vec<QuotaRow>,
    kiro_method: String,
    kiro_region: String,
    kiro_arn: String,
}

fn conn_text(v: &serde_json::Value, field: &str) -> String {
    v.get(field)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn conn_from_api(v: &serde_json::Value) -> Option<Conn> {
    let obj = v.as_object()?;
    let id = obj.get("id").and_then(serde_json::Value::as_str)?;
    let psd = obj
        .get("providerSpecificData")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    // ponytail: GET /api/connections tidak memproduksi field quota rows; quotas conn nyata kosong, jangan fabrikasi angka.
    Some(Conn {
        id: id.to_string(),
        provider: conn_text(v, "provider"),
        name: conn_text(v, "name"),
        email: conn_text(v, "email"),
        auth_type: conn_text(v, "authType").to_lowercase(),
        is_active: obj
            .get("isActive")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
        quotas: Vec::new(),
        kiro_method: conn_text(&psd, "authMethod"),
        kiro_region: {
            let region = conn_text(&psd, "region");
            if !region.is_empty() {
                region
            } else {
                let arn = conn_text(&psd, "profileArn");
                if arn.is_empty() {
                    String::new()
                } else {
                    arn.split(':').nth(3).unwrap_or("").to_string()
                }
            }
        },
        kiro_arn: conn_text(&psd, "profileArn"),
    })
}

// ponytail: preview lokal tampil selama loading; diganti GET /api/connections bila sukses array.
fn preview_conns() -> Vec<Conn> {
    fn qr(name: &str, used: f64, total: f64, remaining_pct: Option<f64>, reset_hours: Option<f64>, unit: &str) -> QuotaRow {
        QuotaRow {
            name: name.to_string(),
            used,
            total,
            remaining_pct,
            reset_hours,
            unit: unit.to_string(),
        }
    }
    vec![
        Conn {
            id: "preview-claude-1".to_string(), provider: "claude".to_string(), name: "claude-preview@example.com".to_string(),
            email: "claude-preview@example.com".to_string(), auth_type: "oauth".to_string(), is_active: true,
            quotas: vec![
                qr("session (5h)", 141.0, 200.0, Some(30.0), Some(3.0), ""),
                qr("weekly (7d)", 612.0, 1500.0, Some(59.0), Some(72.0), ""),
                qr("weekly opus (7d)", 88.0, 400.0, Some(78.0), Some(72.0), ""),
            ],
            kiro_method: String::new(), kiro_region: String::new(), kiro_arn: String::new(),
        },
        Conn {
            id: "preview-codex-1".to_string(), provider: "codex".to_string(), name: "Codex Preview".to_string(), email: String::new(), auth_type: "oauth".to_string(), is_active: true,
            quotas: vec![
                qr("5h", 34.0, 80.0, Some(58.0), Some(2.0), ""),
                qr("Weekly", 470.0, 500.0, Some(6.0), Some(96.0), ""),
                qr("Review (Weekly)", 12.0, 100.0, Some(88.0), Some(96.0), ""),
            ],
            kiro_method: String::new(), kiro_region: String::new(), kiro_arn: String::new(),
        },
        Conn {
            id: "preview-kiro-1".to_string(), provider: "kiro".to_string(), name: "Kiro Preview".to_string(), email: String::new(), auth_type: "oauth".to_string(), is_active: true,
            quotas: vec![
                qr("Requests", 820.0, 2000.0, None, Some(120.0), ""),
                qr("Credits", 41.5, 100.0, None, Some(120.0), "credits"),
            ],
            kiro_method: "AWS Builder ID".to_string(), kiro_region: "us-east-1".to_string(),
            kiro_arn: "arn:aws:codewhisperer:us-east-1:000000000000:profile/preview".to_string(),
        },
        Conn {
            id: "preview-gemini-1".to_string(), provider: "gemini".to_string(), name: "Gemini Preview".to_string(), email: String::new(), auth_type: "oauth".to_string(), is_active: false,
            quotas: vec![
                qr("gemini_session", 120.0, 1000.0, Some(88.0), Some(4.0), ""),
                qr("gemini_weekly", 3000.0, 10000.0, Some(70.0), Some(90.0), ""),
            ],
            kiro_method: String::new(), kiro_region: String::new(), kiro_arn: String::new(),
        },
        Conn {
            id: "preview-opendesign-1".to_string(), provider: "opendesign-go".to_string(), name: "OpenDesign Go Preview".to_string(), email: String::new(), auth_type: "apikey".to_string(), is_active: true,
            quotas: Vec::new(),
            kiro_method: String::new(), kiro_region: String::new(), kiro_arn: String::new(),
        },
    ]
}

fn provider_label(id: &str) -> &'static str {
    AI_PROVIDER_NAMES.iter().find(|(k, _)| *k == id).map(|(_, v)| *v).unwrap_or("Provider")
}

fn conn_label(c: &Conn) -> Option<String> {
    if !c.name.trim().is_empty() {
        Some(c.name.clone())
    } else if !c.email.trim().is_empty() {
        Some(c.email.clone())
    } else {
        None
    }
}

fn conn_secondary(c: &Conn) -> Option<String> {
    if !c.email.trim().is_empty() && c.email != c.name {
        Some(c.email.clone())
    } else {
        None
    }
}

fn fmt_reset_hours(h: f64) -> String {
    // Setara formatResetTime asal: <60m "Xm", <24h "Xh Ym", selainnya "Xd Yh Zm".
    if h <= 0.0 {
        return "-".to_string();
    }
    let total_min = (h * 60.0).ceil() as i64;
    if total_min < 60 {
        return format!("{}m", total_min);
    }
    let th = total_min / 60;
    let rm = total_min % 60;
    if th < 24 {
        return format!("{}h {}m", th, rm);
    }
    format!("{}d {}h {}m", th / 24, th % 24, rm)
}

fn fmt_ago_hours(h: f64) -> String {
    if h <= 0.0 {
        return "Expired".to_string();
    }
    let th = h.ceil() as i64;
    let d = th / 24;
    if d > 0 {
        format!("{}d {}h", d, th % 24)
    } else {
        format!("{}h", th)
    }
}

fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        super::fmt_int(v as i64)
    } else {
        format!("{}", v)
    }
}

fn earliest_reset(c: &Conn) -> f64 {
    c.quotas.iter().filter_map(|q| q.reset_hours).fold(f64::INFINITY, f64::min)
}

fn availability(c: &Conn) -> &'static str {
    let measured: Vec<&QuotaRow> = c.quotas.iter().filter(|q| q.total > 0.0).collect();
    if measured.is_empty() {
        return "unknown";
    }
    if measured.iter().any(|q| q.remaining() <= 5) {
        "depleted"
    } else {
        "available"
    }
}

fn reset_credit_count(c: &Conn) -> i64 {
    match c.id.as_str() {
        "preview-claude-1" => 2,
        "preview-codex-1" => 1,
        _ => 0,
    }
}

// ponytail: static preview reset credits; ganti dengan respons API asal saat endpoint area ini terport.
const CLAUDE_GRANTS: &[(&str, i64, i64, &str, &str, f64, &str)] = &[
    ("Weekly reset", 1, 1, "session + weekly limits", "Dec 27, 2026, 12:00 PM", 312.0, "usable now"),
    ("Session reset", 1, 1, "session limits", "Dec 20, 2026, 12:00 PM", 144.0, "at limit only"),
];
const CODEX_CREDITS: &[(&str, &str, &str, f64)] = &[
    ("available", "Nov 24, 2026, 12:00 PM", "Dec 24, 2026, 12:00 PM", 240.0),
    ("used", "Oct 15, 2026, 12:00 PM", "Dec 9, 2026, 12:00 PM", -120.0),
];

#[component]
pub fn QuotaPage() -> impl IntoView {
    let (provider_filter, set_provider_filter) = signal("all".to_string());
    let (provider_menu_open, set_provider_menu_open) = signal(false);
    let (account_filter, set_account_filter) = signal("all".to_string());
    let (quota_sort_mode, set_quota_sort_mode) = signal("default".to_string());
    let (expiring_first, set_expiring_first) = signal(false);
    let (auto_refresh, set_auto_refresh) = signal(true);
    let (page, set_page) = signal(1i64);
    let (page_size, set_page_size) = signal(CONNECTIONS_PAGE_SIZE);
    let (custom_size_input, set_custom_size_input) = signal(CONNECTIONS_PAGE_SIZE.to_string());
    // ponytail: visibility codex kini GET+PUT nyata dengan rollback; auto-ping tetap lokal.
    let (hidden_codex, set_hidden_codex) = signal(vec!["Weekly".to_string()]);
    // ponytail: settings visibility terbaca hanya bila quotaVisibility.codex.hidden array string; selain itu preview lama.
    let visibility_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if visibility_fired.get_untracked() {
            return;
        }
        visibility_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/settings").await {
                if v.is_object() {
                    if let Some(items) = v
                        .get("quotaVisibility")
                        .and_then(|q| q.get("codex"))
                        .and_then(|c| c.get("hidden"))
                        .and_then(serde_json::Value::as_array)
                    {
                        let list: Vec<String> = items
                            .iter()
                            .filter_map(|item| item.as_str().map(|s| s.to_string()))
                            .collect();
                        set_hidden_codex.set(list);
                    }
                }
            }
        });
    });
    let copied = RwSignal::new(None::<String>);

    let (edit_conn, set_edit_conn) = signal(Option::<String>::None);
    let (schedule_conn, set_schedule_conn) = signal(Option::<String>::None);
    let (cred_conn, set_cred_conn) = signal(Option::<String>::None);
    let (cred_key, set_cred_key) = signal(String::new());
    let (cred_ws, set_cred_ws) = signal(String::new());
    let (cred_error, set_cred_error) = signal(String::new());
    let (reset_confirm_id, set_reset_confirm_id) = signal(Option::<String>::None);
    // ponytail: modal reset-credits menyimpan id koneksi + jenisnya; data dari konstanta preview.
    let (credits_conn_id, set_credits_conn_id) = signal(Option::<String>::None);

    let (conns, set_conns) = signal(preview_conns());
    // ponytail: preview lokal tampil selama loading; diganti GET /api/connections bila sukses array.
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
                set_conns.set(items.iter().filter_map(conn_from_api).collect());
            }
        });
    });

    let provider_options: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        for c in conns.get_untracked() {
            if !v.contains(&c.provider) {
                v.push(c.provider.clone());
            }
        }
        v
    };
    let provider_options2 = provider_options.clone();

    let filtered = move || {
        let pf = provider_filter.get();
        let af = account_filter.get();
        let mut list: Vec<Conn> = conns
            .get()
            .into_iter()
            .filter(|c| pf == "all" || c.provider == pf.as_str())
            .filter(|c| match af.as_str() {
                "active" => c.is_active,
                "inactive" => !c.is_active,
                _ => true,
            })
            .collect();
        let ef = expiring_first.get();
        let sm = quota_sort_mode.get();
        if pf == "codex" && sm != "default" {
            list.sort_by(|a, b| {
                let ra = a.quotas.first().map(|q| q.remaining()).unwrap_or(i64::MAX);
                let rb = b.quotas.first().map(|q| q.remaining()).unwrap_or(i64::MAX);
                let d = if sm == "remaining-asc" { ra.cmp(&rb) } else { rb.cmp(&ra) };
                d.then_with(|| conn_label(a).unwrap_or_default().cmp(&conn_label(b).unwrap_or_default()))
            });
        } else if ef {
            list.sort_by(|a, b| {
                let (ra, rb) = (earliest_reset(a), earliest_reset(b));
                ra.partial_cmp(&rb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.provider.cmp(&b.provider))
                    .then_with(|| conn_label(a).unwrap_or_default().cmp(&conn_label(b).unwrap_or_default()))
            });
        } else {
            // groupByProviderStable: urutan provider pertama muncul, urutan asli dalam grup.
            let mut seen: Vec<String> = Vec::new();
            let mut out: Vec<Conn> = Vec::new();
            for c in list.iter() {
                if !seen.contains(&c.provider) {
                    seen.push(c.provider.clone());
                }
            }
            for p in seen {
                out.extend(
                    list.iter()
                        .filter(|c| c.provider == p)
                        .cloned()
                        .collect::<Vec<_>>(),
                );
            }
            list = out;
        }
        list
    };

    let total_pages = move || {
        let n = filtered().len() as i64;
        let ps = page_size.get().max(1);
        ((n + ps - 1) / ps).max(1)
    };
    let paged = move || {
        let list = filtered();
        let start = (((page.get() - 1) * page_size.get()).max(0)) as usize;
        let end = (start + page_size.get().max(1) as usize).min(list.len());
        list[start..end].to_vec()
    };
    let has_reset = move || filtered().iter().any(|c| earliest_reset(c).is_finite());
    let depleted_any = move || filtered().iter().any(|c| c.is_active && availability(c) == "depleted");
    let available_any = move || filtered().iter().any(|c| !c.is_active && availability(c) == "available");

    let set_provider = move |v: String| {
        if provider_filter.get() != v {
            set_page.set(1);
        }
        set_provider_filter.set(v);
        set_provider_menu_open.set(false);
    };

    let empty_state = move || {
        if !provider_filter.with(|p| p.is_empty()) && filtered().is_empty() {
            let pf = provider_filter.get();
            let af = account_filter.get();
            let desc = if pf == "all" {
                "Try changing the account status filter to see more quota trackers.".to_string()
            } else {
                format!(
                    "No {} accounts found for {}.",
                    match af.as_str() {
                        "inactive" => "turned off",
                        "active" => "active",
                        _ => "matching",
                    },
                    pf
                )
            };
            ("filter_alt_off", "No Accounts Match Current Filters", desc)
        } else {
            ("filter_alt_off", "No Accounts On This Page", "Try moving to another page or refreshing the current filters.".to_string())
        }
    };

    view! {
        {move || {
            let provider_options2 = provider_options2.clone();
            let (e_icon, e_title, e_desc) = empty_state();
            if filtered().is_empty() {
                Some(view! {
                    <div class="space-y-6">
                        <Card pad=Pad::Md>
                            <div class="py-12 text-center">
                                <span class="material-symbols-outlined text-[64px] text-text-muted opacity-20">{e_icon}</span>
                                <h3 class="mt-4 text-lg font-semibold text-text-primary">{e_title}</h3>
                                <p class="mx-auto mt-2 max-w-md text-sm text-text-muted">{e_desc}</p>
                            </div>
                        </Card>
                    </div>
                }.into_any())
            } else {
                Some(view! {
                    <div class="space-y-6">
                        <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-end">
                            <div class="flex flex-wrap items-center gap-1.5">
                                <div class="relative">
                                    <button type="button"
                                        class="flex h-9 items-center justify-between gap-1.5 rounded-full px-3 text-xs text-text-primary lg-inset transition-colors hover:bg-black/5 dark:hover:bg-white/10"
                                        aria-haspopup="menu" aria-expanded=move || provider_menu_open.get()
                                        title="Filter quota providers"
                                        on:click=move |_| set_provider_menu_open.update(|v| *v = !*v)>
                                        <span class="flex min-w-0 items-center gap-1.5">
                                            {move || if provider_filter.get() == "all" {
                                                view! { <span class="material-symbols-outlined text-text-muted" style="font-size: 16px">"apps"</span> }.into_any()
                                            } else {
                                                let pf = provider_filter.get();
                                                let src_i = provider_icon_src(&pf); let alt_i = pf.clone(); let fb_i = pf.chars().take(2).collect::<String>().to_uppercase(); view! { <ProviderIconImg src=src_i alt=alt_i size=18 class="size-[18px] rounded object-contain" fallback_text=fb_i /> }.into_any()
                                            }}
                                            <span class="hidden truncate lg:inline">
                                                {move || if provider_filter.get() == "all" { "All providers".to_string() } else { provider_label(&provider_filter.get()).to_string() }}
                                            </span>
                                        </span>
                                        <span class="material-symbols-outlined text-text-muted" style="font-size: 12px">"expand_more"</span>
                                    </button>
                                    {move || if provider_menu_open.get() {
                                        Some(view! {
                                            <div>
                                                <button type="button" class="fixed inset-0 z-30 bg-transparent" aria-label="Close provider filter"
                                                    on:click=move |_| set_provider_menu_open.set(false) />
                                                <div class="absolute left-0 z-40 mt-2 w-64 overflow-hidden rounded-[16px] lg-menu lg-materialize p-1.5 sm:w-72">
                                                    <button type="button"
                                                        class=move || format!("flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm transition-colors {}", if provider_filter.get() == "all" { "bg-primary/10 text-primary" } else { "text-text-primary hover:bg-black/5 dark:hover:bg-white/10" })
                                                        on:click={let s = set_provider; move |_| s("all".to_string())}>
                                                        <span class="material-symbols-outlined text-[22px]">"apps"</span>
                                                        <span class="font-medium">"All providers"</span>
                                                        {move || if provider_filter.get() == "all" { Some(view! { <span class="material-symbols-outlined ml-auto text-[20px]">"check"</span> }) } else { None }}
                                                    </button>
                                                    <div class="my-1 h-px bg-black/10 dark:bg-white/10" />
                                                    <div class="max-h-72 overflow-y-auto pr-1">
                                                        {provider_options2.iter().map(|p| {
                                                            let p_owned = p.to_string();
                                                            let p_class = p_owned.clone();
                                                            view! {
                                                                <button type="button"
                                                                    class=move || format!("flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm transition-colors {}", if provider_filter.get() == p_class { "bg-primary/10 text-primary" } else { "text-text-primary hover:bg-black/5 dark:hover:bg-white/10" })
                                                                    on:click={let s = set_provider; let pv = p.to_string(); move |_| s(pv.clone())}>
                                                                    {let src_i = provider_icon_src(p); let alt_i = p.to_string(); let fb_i = p.chars().take(2).collect::<String>().to_uppercase(); view! { <ProviderIconImg src=src_i alt=alt_i size=24 class="size-6 rounded-md object-contain" fallback_text=fb_i /> }}
                                                                    <span class="font-medium">{provider_label(p)}</span>
                                                                    {move || if provider_filter.get() == p_owned.clone() { Some(view! { <span class="material-symbols-outlined ml-auto text-[20px]">"check"</span> }) } else { None }}
                                                                </button>
                                                            }
                                                        }).collect_view()}
                                                    </div>
                                                </div>
                                            </div>
                                        }.into_any())
                                    } else { None }}
                                </div>

                                <div class="relative">
                                    <span class="material-symbols-outlined pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-text-muted" style="font-size: 16px">"account_circle"</span>
                                    <select class="h-9 rounded-full pl-9 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
                                        aria-label="Filter accounts by status"
                                        prop:value=move || account_filter.get()
                                        on:change=move |ev| {
                                            let v = event_target_value(&ev);
                                            if v != account_filter.get() { set_page.set(1); }
                                            set_account_filter.set(v);
                                        }>
                                        {ACCOUNT_FILTER_OPTIONS.iter().map(|(v, l)| { let v2 = v.to_string(); let l2 = l.to_string(); view! { <option value=v2>{l2}</option> } }).collect_view()}
                                    </select>
                                </div>

                                {move || if provider_filter.get() == "codex" {
                                    Some(view! {
                                        <select class="h-9 rounded-full px-3 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
                                            aria-label="Sort Codex quotas by remaining"
                                            prop:value=move || quota_sort_mode.get()
                                            on:change=move |ev| set_quota_sort_mode.set(event_target_value(&ev))>
                                            {QUOTA_SORT_OPTIONS.iter().map(|(v, l)| { let v2 = v.to_string(); let l2 = l.to_string(); view! { <option value=v2>{l2}</option> } }).collect_view()}
                                        </select>
                                    }.into_any())
                                } else { None }}

                                <button type="button"
                                    disabled=move || !expiring_first.get() && !has_reset()
                                    aria-pressed=move || expiring_first.get()
                                    class=move || format!("flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs transition-colors {}", if expiring_first.get() { "border border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400" } else { "text-text-muted lg-inset hover:text-text-primary" })
                                    title="Sort accounts by earliest quota reset time"
                                    on:click=move |_| set_expiring_first.update(|v| *v = !*v)>
                                    <span class="material-symbols-outlined" style="font-size: 16px">"hourglass_top"</span>
                                    <span class="hidden sm:inline">"Expiring first"</span>
                                </button>

                                <button type="button" disabled=move || !depleted_any()
                                    class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-red-500 lg-inset transition-colors disabled:opacity-50"
                                    title="Disable connections with depleted quota on the current page">
                                    <span class="material-symbols-outlined" style="font-size: 16px">"block"</span>
                                    <span class="hidden sm:inline">"Turn off Empty"</span>
                                </button>

                                <button type="button" disabled=move || !available_any()
                                    class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-emerald-500 lg-inset transition-colors disabled:opacity-50"
                                    title="Enable connections that still have quota on the current page">
                                    <span class="material-symbols-outlined" style="font-size: 16px">"check_circle"</span>
                                    <span class="hidden sm:inline">"Turn on Available"</span>
                                </button>

                                <button type="button"
                                    class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-text-muted transition-colors hover:text-text-primary lg-inset"
                                    title=move || if auto_refresh.get() { "Disable auto-refresh" } else { "Enable auto-refresh" }
                                    on:click=move |_| set_auto_refresh.update(|v| *v = !*v)>
                                    <span class=move || format!("material-symbols-outlined {}", if auto_refresh.get() { "text-primary" } else { "text-text-muted" }) style="font-size: 16px">
                                        {move || if auto_refresh.get() { "toggle_on" } else { "toggle_off" }}
                                    </span>
                                    <span class="hidden text-text-primary sm:inline">"Auto-refresh"</span>
                                    {move || if auto_refresh.get() { Some(view! { <span class="text-[10px] tabular-nums text-text-muted">"(60s)"</span> }) } else { None }}
                                </button>

                                <button type="button"
                                    class="flex size-9 shrink-0 items-center justify-center rounded-full text-text-primary transition-colors hover:bg-black/5 lg-inset disabled:opacity-50 dark:hover:bg-white/5"
                                    title="Refresh all" aria-label="Refresh all" disabled=true>
                                    <span class="material-symbols-outlined" style="font-size: 16px">"refresh"</span>
                                </button>
                            </div>
                        </div>

                        {move || if expiring_first.get() {
                            Some(view! {
                                <div class="rounded-xl border border-amber-500/20 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
                                    "Expiring-first currently reorders accounts inside the current page. Cross-page ordering still follows backend pagination."
                                </div>
                            })
                        } else { None }}

                        <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
                            {move || paged().into_iter().map(|conn| {
                                let c = conn;
                                let cid = c.id.clone();
                                let cid_reset = cid.clone();
                                let cid_credits = cid.clone();
                                let cid_sched = cid.clone();
                                let cid_edit = cid.clone();
                                let cid_cred = cid.clone();
                                let cprovider = c.provider.clone();
                                let cauth = c.auth_type.clone();
                                let cactive_view = c.is_active;
                                let cactive_toggle = c.is_active;
                                let cprovider_icon = cprovider.clone();
                                let cprovider_label = cprovider.clone();
                                let clabel = conn_label(&c);
                                let csecondary = conn_secondary(&c);
                                let ckiro_method = c.kiro_method.clone();
                                let ckiro_region = c.kiro_region.clone();
                                let ckiro_arn = c.kiro_arn.clone();
                                let ckiromethod = ckiro_method.clone();
                                let ckiromregion = ckiro_region.clone();
                                let ckiromarn = ckiro_arn.clone();
                                let cid_copy_click = cid.clone();
                                let cid_copy_icon = cid.clone();
                                let is_codex_hidden_section = c.provider == "codex";
                                let visible_quotas: Vec<QuotaRow> = c.quotas.iter().filter(|q| {
                                    !(is_codex_hidden_section && hidden_codex.with(|h| h.iter().any(|x| x == &q.name)))
                                }).cloned().collect();
                                let hidden_rows: Vec<QuotaRow> = c.quotas.iter().filter(|q| {
                                    is_codex_hidden_section && hidden_codex.with(|h| h.iter().any(|x| x == &q.name))
                                }).cloned().collect();

                                let quota_rows = if visible_quotas.is_empty() && c.quotas.is_empty() {
                                    // ponytail: conn nyata quotas kosong dari GET /api/connections; baris quota tidak dibuat.
                                    None
                                } else {
                                    Some(view! {
                                        <div class="space-y-px">
                                            {visible_quotas.iter().map(|q| {
                                                let (txt, bg, bg_light, emoji) = q.colors();
                                                let rem = q.remaining();
                                                let countdown = q.reset_hours.map(fmt_reset_hours).unwrap_or_else(|| "-".to_string());
                                                let usage_title = format!("{} / ∞", fmt_num(q.used));
                                                let usage_label = if q.unit.is_empty() {
                                                    format!("{} / {}", fmt_num(q.used), if q.total > 0.0 { fmt_num(q.total) } else { "∞".to_string() })
                                                } else {
                                                    format!("{} / {} {}", fmt_num(q.used), if q.total > 0.0 { fmt_num(q.total) } else { "∞".to_string() }, q.unit)
                                                };
                                                view! {
                                                    <div class="flex items-center gap-2 hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors py-0.5 px-1.5">
                                                        <div class="flex w-36 min-w-0 items-center gap-1.5">
                                                            <span class="shrink-0 text-[10px]">{emoji}</span>
                                                            <span class="text-[11px] font-medium text-text-primary truncate">{q.name.clone()}</span>
                                                        </div>
                                                        <div class="min-w-0 flex-1 space-y-0.5">
                                                            <div role="progressbar" aria-label=format!("{} remaining", q.name) aria-valuemin="0" aria-valuemax="100"
                                                                aria-valuenow=rem.clamp(0, 100)
                                                                class=format!("h-1 rounded-full overflow-hidden border {} {}", bg_light, if rem == 0 { "border-border" } else { "border-transparent" })>
                                                                <div class=format!("h-full transition-all duration-300 {}", bg) style=format!("width:{}%", rem.min(100)) />
                                                            </div>
                                                            <div class="flex items-center justify-between gap-1 min-w-0 text-[10px]">
                                                                <span class="truncate tabular-nums text-text-muted" title=usage_title>{usage_label}</span>
                                                                <span class=format!("font-medium tabular-nums shrink-0 {}", txt)>{format!("{}%", rem)}</span>
                                                            </div>
                                                        </div>
                                                        <div class="min-w-0 shrink">
                                                            {if countdown != "-" {
                                                                Some(view! {
                                                                    <div class="text-[11px] text-text-primary font-medium truncate" title=countdown.clone()>{format!("in {}", countdown)}</div>
                                                                }.into_any())
                                                            } else {
                                                                Some(view! { <div class="text-[11px] text-text-muted italic">"N/A"</div> }.into_any())
                                                            }}
                                                        </div>
                                                        <button type="button"
                                                            class="inline-flex shrink-0 items-center justify-center rounded-md text-text-muted transition-colors hover:bg-black/5 hover:text-text-primary dark:hover:bg-white/5 h-5 w-5"
                                                            title="Hide this quota row" aria-label=format!("Hide quota {}", q.name)
                                                            on:click={let n = q.name.to_string(); move |_| {
                                                                let snapshot = hidden_codex.get_untracked();
                                                                set_hidden_codex.update(|h| if !h.contains(&n) { h.push(n.clone()); });
                                                                let next = hidden_codex.get_untracked();
                                                                leptos::task::spawn_local(async move {
                                                                    if crate::api::put_json("/api/settings", &serde_json::json!({"quotaVisibility": {"codex": {"hidden": next}}})).await.is_err() {
                                                                        set_hidden_codex.set(snapshot);
                                                                    }
                                                                });
                                                            }}>
                                                            <span class="material-symbols-outlined text-[15px]">"visibility_off"</span>
                                                        </button>
                                                    </div>
                                                }
                                            }).collect_view()}
                                        </div>
                                    }.into_any())
                                };

                                let is_opendesign_empty = cprovider == "opendesign-go" && c.quotas.is_empty();
                                let reset_count = reset_credit_count(&c);
                                let show_reset_buttons = cprovider == "codex" || cid == "preview-claude-1";

                                view! {
                                    <Card pad=Pad::None class=if !cactive_view { "min-w-0 opacity-60" } else { "min-w-0" }>
                                        <div class="border-b border-black/10 px-3 py-2 dark:border-white/10">
                                            <div class="flex items-center justify-between gap-2">
                                                <div class="flex min-w-0 items-center gap-2">
                                                    <div class="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-md">
                                                        {let src_i = provider_icon_src(&cprovider_icon); let alt_i = cprovider_icon.clone(); let fb_i = cprovider_icon.chars().take(2).collect::<String>().to_uppercase(); view! { <ProviderIconImg src=src_i alt=alt_i size=32 class="object-contain" fallback_text=fb_i /> }}
                                                    </div>
                                                    <div class="min-w-0">
                                                        <h3 class="truncate text-sm font-semibold text-text-primary">{provider_label(&cprovider_label)}</h3>
                                                        {clabel.clone().map(|l| view! { <p class="truncate text-xs text-text-muted">{l.clone()}</p> })}
                                                        {csecondary.clone().map(|l| view! { <p class="truncate text-[11px] text-text-muted/80">{l.clone()}</p> })}
                                                        {if cprovider == "kiro" {
                                                            Some(view! {
                                                                <div class="mt-1 flex flex-wrap items-center gap-1">
                                                                    <span class="rounded-full bg-brand-500/10 px-2 py-0.5 text-[10px] font-semibold text-brand-600 dark:text-brand-300">{ckiromethod.clone()}</span>
                                                                    {if !ckiromregion.is_empty() {
                                                                        Some(view! { <span class="rounded-full bg-blue-500/10 px-2 py-0.5 text-[10px] font-semibold text-blue-600 dark:text-blue-400">{ckiromregion.clone()}</span> })
                                                                    } else { None }}
                                                                    <span class=if !cactive_view { "rounded-full px-2 py-0.5 text-[10px] font-semibold bg-surface-2 text-text-muted" } else { "rounded-full px-2 py-0.5 text-[10px] font-semibold bg-green-500/10 text-green-700 dark:text-green-400" }>
                                                                        {if !cactive_view { "disabled" } else { "active" }}
                                                                    </span>
                                                                    {if !ckiromarn.is_empty() {
                                                                        let arn = ckiromarn.clone();
                                                                        Some(view! {
                                                                            <button type="button" title=arn.clone()
                                                                                class="inline-flex max-w-full items-center gap-1 rounded-full border border-border-subtle px-2 py-0.5 text-[10px] text-text-muted transition-colors hover:text-primary"
                                                                                on:click={let arn2 = arn.clone(); let id2 = cid_copy_click.clone(); move |_| copy_local(&arn2, copied, &id2)}>
                                                                                <span class="material-symbols-outlined text-[12px]">{move || if copied.with(|x| x.as_deref() == Some(cid_copy_icon.as_str())) { "check" } else { "content_copy" }}</span>
                                                                                <code class="truncate font-mono">{arn.clone()}</code>
                                                                            </button>
                                                                        })
                                                                    } else { None }}
                                                                </div>
                                                            }.into_any())
                                                        } else { None }}
                                                    </div>
                                                </div>

                                                <div class="flex shrink-0 items-center gap-1">
                                                    {if show_reset_buttons {
                                                        Some(view! {
                                                            <div class="flex items-center gap-1">
                                                                <button type="button" disabled=reset_count <= 0
                                                                    aria-label={if reset_count > 0 { format!("Use one {} reset credit. {} available.", if cprovider == "codex" { "Codex" } else { "Claude limit" }, reset_count) } else { format!("No {} reset credits available", if cprovider == "codex" { "Codex" } else { "Claude limit" }) }}
                                                                    title={if reset_count > 0 { format!("Use your reset now ({} left) · refills session + weekly limits", reset_count) } else { "No reset credits available".to_string() }}
                                                                    class=format!("flex h-8 min-w-10 items-center justify-center gap-1 rounded-lg border px-2 text-[11px] font-medium tabular-nums transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary/60 disabled:cursor-not-allowed disabled:opacity-60 {}", if reset_count > 0 { "border-primary/30 bg-primary/5 text-primary hover:bg-primary/10" } else { "lg-inset text-text-muted" })
                                                                    on:click={let id = cid_reset.clone(); move |_| set_reset_confirm_id.set(Some(id.clone()))}>
                                                                    <span class="material-symbols-outlined text-[15px]">"restart_alt"</span>
                                                                    <span>{reset_count}</span>
                                                                </button>
                                                                <button type="button"
                                                                    aria-label={if cprovider == "codex" { "View Codex reset credit expiry" } else { "View Claude Code reset expiry" }}
                                                                    title={if cprovider == "codex" { "View Codex reset credit expiry" } else { "View Claude Code reset expiry" }}
                                                                    class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-muted transition-colors hover:bg-black/5 hover:text-primary disabled:cursor-not-allowed disabled:opacity-50 dark:border-white/10 dark:hover:bg-white/5"
                                                                    on:click={let id = cid_credits.clone(); move |_| set_credits_conn_id.set(Some(id.clone()))}>
                                                                    <span class="material-symbols-outlined text-[17px]">"schedule"</span>
                                                                </button>
                                                            </div>
                                                        }.into_any())
                                                    } else { None }}

                                                    {if (cprovider == "claude" || cprovider == "codex") && cauth == "oauth" {
                                                        Some(view! {
                                                            <button type="button" aria-label="Configure auto-ping"
                                                                title=if cprovider == "codex" { "Auto-starts the next 5h Codex window after reset or on schedule. Click to configure." } else { "Auto-starts a new window on quota reset or fixed schedule. Click to configure." }
                                                                class=if cid_sched == "preview-claude-1" { "flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:bg-black/5 dark:hover:bg-white/5 text-primary" } else { "flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:bg-black/5 dark:hover:bg-white/5 text-text-muted" }
                                                                on:click={let id = cid_sched.clone(); move |_| set_schedule_conn.set(Some(id.clone()))}>
                                                                <span class="material-symbols-outlined text-[18px]">"bolt"</span>
                                                            </button>
                                                        }.into_any())
                                                    } else { None }}

                                                    <button type="button" title="Refresh quota" aria-label="Refresh quota"
                                                        class="flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:bg-black/5 disabled:opacity-50 dark:hover:bg-white/5" disabled=true>
                                                        <span class="material-symbols-outlined text-[18px] text-text-muted">"refresh"</span>
                                                    </button>
                                                    <button type="button" title="Edit connection" aria-label="Edit connection"
                                                        class="flex h-8 w-8 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary disabled:opacity-50 dark:hover:bg-white/5"
                                                        on:click={let id = cid_edit.clone(); move |_| set_edit_conn.set(Some(id.clone()))}>
                                                        <span class="material-symbols-outlined text-[18px]">"edit"</span>
                                                    </button>
                                                    <button type="button" title="Delete connection" aria-label="Delete connection"
                                                        class="flex h-8 w-8 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10 disabled:opacity-50">
                                                        <span class="material-symbols-outlined text-[18px]">"delete"</span>
                                                    </button>
                                                    <div class="inline-flex items-center pl-0.5" title=if cactive_toggle { "Disable connection" } else { "Enable connection" }>
                                                        <ToggleBtn checked=Signal::derive(move || cactive_toggle) small=true disabled=true />
                                                    </div>
                                                </div>
                                            </div>
                                        </div>

                                        <div class="px-2 py-1.5">
                                            {quota_rows}
                                            {if is_opendesign_empty {
                                                Some(view! {
                                                    <div class="flex flex-col items-center justify-center gap-2 py-5 text-center">
                                                        <span class="material-symbols-outlined text-[26px] text-text-muted">"key"</span>
                                                        <p class="max-w-[280px] text-xs leading-relaxed text-text-muted">
                                                            "Quota needs the Control Key (vela_ctrl_...), which the web console never shows. Sign in on the provider page to get it automatically, or paste a key you already have."
                                                        </p>
                                                        <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="add".to_string()
                                                            on_click=Callback::new({let id = cid_cred.clone(); move |_| { set_cred_key.set(String::new()); set_cred_ws.set(String::new()); set_cred_error.set(String::new()); set_cred_conn.set(Some(id.clone())); }})>
                                                            "Add Control Key"
                                                        </Btn>
                                                    </div>
                                                }.into_any())
                                            } else { None }}
                                            {if !hidden_rows.is_empty() {
                                                Some(view! {
                                                    <div class="mt-2 flex min-w-0 items-center gap-1 border-t border-black/5 pt-2 text-[10px] text-text-muted dark:border-white/5">
                                                        <span class="material-symbols-outlined shrink-0 text-[14px]">"visibility_off"</span>
                                                        <span class="shrink-0">"Hidden:"</span>
                                                        <div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto whitespace-nowrap pb-2">
                                                            {hidden_rows.iter().map(|q| {
                                                                let n = q.name.to_string();
                                                                view! {
                                                                    <button type="button"
                                                                        class="shrink-0 rounded-md border border-black/10 px-1.5 py-0.5 transition-colors hover:bg-black/5 hover:text-text-primary dark:border-white/10 dark:hover:bg-white/5"
                                                                        title="Show this quota row"
                                                                        on:click={let n2 = n.clone(); move |_| {
                                                                            let snapshot = hidden_codex.get_untracked();
                                                                            set_hidden_codex.update(|h| h.retain(|x| x != &n2));
                                                                            let next = hidden_codex.get_untracked();
                                                                            leptos::task::spawn_local(async move {
                                                                                if crate::api::put_json("/api/settings", &serde_json::json!({"quotaVisibility": {"codex": {"hidden": next}}})).await.is_err() {
                                                                                    set_hidden_codex.set(snapshot);
                                                                                }
                                                                            });
                                                                        }}>
                                                                        {q.name.clone()}
                                                                    </button>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                    </div>
                                                }.into_any())
                                            } else { None }}
                                        </div>
                                    </Card>
                                }
                            }).collect_view()}
                        </div>

                        {move || if total_pages() > 1 {
                            let tp = total_pages();
                            let pg = page.get();
                            let total = filtered().len() as i64;
                            let ps = page_size.get();
                            let start = if total == 0 { 0 } else { (pg - 1) * ps + 1 };
                            let end = (pg * ps).min(total);
                            let is_custom = !ACCOUNT_PAGE_SIZE_OPTIONS.contains(&ps);
                            Some(view! {
                                <div class="rounded-xl border border-border bg-surface-2 px-3 py-2">
                                    <div class="flex flex-wrap items-center justify-between gap-2">
                                        <span class="text-xs text-text-muted">{format!("Showing {}-{} of {}", start, end, total)}</span>
                                        <div class="flex flex-wrap items-center gap-2">
                                            <select class="h-9 rounded-full px-3 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
                                                aria-label="Accounts per page"
                                                prop:value=move || if is_custom { "custom".to_string() } else { page_size.get().to_string() }
                                                on:change=move |ev| {
                                                    let v = event_target_value(&ev);
                                                    if v != "custom" {
                                                        if let Ok(n) = v.parse::<i64>() {
                                                            set_page.set(1);
                                                            set_page_size.set(n);
                                                            set_custom_size_input.set(n.to_string());
                                                        }
                                                    }
                                                }>
                                                {ACCOUNT_PAGE_SIZE_OPTIONS.iter().map(|n| view! { <option value=n.to_string()>{format!("{} / page", n)}</option> }).collect_view()}
                                                <option value="custom">"Custom"</option>
                                            </select>
                                            <input type="number" min="1" max="500" inputmode="numeric"
                                                class="h-8 w-20 rounded-[12px] px-2 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
                                                aria-label="Custom accounts per page" placeholder="Custom"
                                                prop:value=move || custom_size_input.get()
                                                on:input=move |ev| set_custom_size_input.set(event_target_value(&ev))
                                                on:blur=move |_| {
                                                    if let Ok(n) = custom_size_input.get().parse::<i64>() {
                                                        let n = n.clamp(1, 500);
                                                        set_page.set(1);
                                                        set_page_size.set(n);
                                                        set_custom_size_input.set(n.to_string());
                                                    } else {
                                                        set_custom_size_input.set(page_size.get().to_string());
                                                    }
                                                } />
                                            <span class="text-xs text-text-muted">{format!("Page {} / {}", pg, tp)}</span>
                                        </div>
                                        <div class="flex items-center gap-1.5">
                                            <button type="button" class="flex h-8 items-center rounded-lg border border-black/10 px-3 text-xs text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
                                                disabled=pg <= 1 on:click=move |_| set_page.set(1)>"First Page"</button>
                                            <button type="button" class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
                                                aria-label="Previous accounts page" disabled=pg <= 1 on:click=move |_| set_page.update(|p| *p = (*p - 1).max(1))>
                                                <span class="material-symbols-outlined text-[16px]">"chevron_left"</span>
                                            </button>
                                            <button type="button" class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
                                                aria-label="Next accounts page" disabled=pg >= tp on:click=move |_| set_page.update(|p| *p = (*p + 1).min(total_pages()))>
                                                <span class="material-symbols-outlined text-[16px]">"chevron_right"</span>
                                            </button>
                                            <button type="button" class="flex h-8 items-center rounded-lg border border-black/10 px-3 text-xs text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
                                                disabled=pg >= tp on:click=move |_| set_page.set(tp)>"Last Page"</button>
                                        </div>
                                    </div>
                                </div>
                            }.into_any())
                        } else { None }}

                        <ConfirmModal open=Signal::derive(move || reset_confirm_id.get().is_some())
                            title=move || {
                                let list = conns.get();
                                let id = reset_confirm_id.get().unwrap_or_default();
                                if list.iter().find(|c| c.id == id).map(|c| c.provider.as_str()) == Some("claude") { "Reset Claude limits?" } else { "Reset Codex limit?" }
                            }
                            message=move || {
                                let list = conns.get();
                                let id = reset_confirm_id.get().unwrap_or_default();
                                let conn = list.iter().find(|c| c.id == id).cloned();
                                let label = conn.as_ref().and_then(conn_label).unwrap_or_else(|| "this account".to_string());
                                let cnt = conn.as_ref().map(reset_credit_count).unwrap_or(0);
                                if conn.as_ref().map(|c| c.provider.as_str()) == Some("claude") {
                                    format!("Refills your session + weekly limits now for {} · your weekly reset day stays Dec 27, 2026, 12:00 PM. This cannot be undone. Resets left: {}.", label, cnt)
                                } else {
                                    format!("Use 1 Codex reset credit for {}. This cannot be undone. Remaining credits: {}.", label, cnt)
                                }
                            }
                            confirm_text="Reset limit".to_string() variant=super::BadgeVariant::Error
                            on_close=Callback::new(move |_| set_reset_confirm_id.set(None))
                            on_confirm=Callback::new(move |_| {
                                // ponytail: reset limit non-operasional di slice statis — dialog ditutup tanpa fetch/sukses palsu.
                                set_reset_confirm_id.set(None);
                            }) />

                        {move || credits_conn_id.get().map(|id| {
                            let list = conns.get();
                            let conn = list.iter().find(|c| c.id == id).cloned();
                            let is_claude = conn.as_ref().map(|c| c.provider.as_str()) == Some("claude");
                            let title = if is_claude { "Claude Code Limit Resets" } else { "Codex Reset Credit Expiry" };
                            let sub = conn.as_ref().and_then(conn_label).unwrap_or_else(|| if is_claude { "Claude account".to_string() } else { "Codex account".to_string() });
                            view! {
                                <div class="fixed inset-0 z-50 flex items-center justify-center px-4">
                                    <div class="absolute inset-0 lg-scrim" aria-hidden="true" on:click=move |_| set_credits_conn_id.set(None) />
                                    <div role="dialog" aria-modal="true" aria-label="Reset credit expiry" tabindex="-1"
                                        class="relative w-full max-w-2xl overflow-hidden rounded-[28px] border border-border lg-glass-strong lg-materialize">
                                        <div class="flex items-start justify-between gap-3 border-b border-border px-4 py-3">
                                            <div class="min-w-0">
                                                <h3 class="text-base font-semibold text-text-primary">{title}</h3>
                                                <p class="mt-0.5 truncate text-xs text-text-muted">{sub}</p>
                                            </div>
                                            <button type="button" class="flex h-8 w-8 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-text-primary dark:hover:bg-white/5"
                                                aria-label="Close reset credit expiry modal" on:click=move |_| set_credits_conn_id.set(None)>
                                                <span class="material-symbols-outlined text-[18px]">"close"</span>
                                            </button>
                                        </div>
                                        <div class="max-h-[70vh] overflow-auto p-4">
                                            {if is_claude {
                                                view! {
                                                    <div class="space-y-3">
                                                        <div class="flex items-center justify-between rounded-xl border border-border bg-surface-2 px-3 py-2 text-xs text-text-muted">
                                                            <span>"2 resets left"</span>
                                                            <span>"Weekly reset day: Dec 27, 2026, 12:00 PM"</span>
                                                        </div>
                                                        <div class="overflow-x-auto rounded-xl border border-black/10 dark:border-white/10">
                                                            <table class="w-full min-w-[560px] text-left text-sm">
                                                                <thead class="bg-black/[0.03] text-xs uppercase tracking-wide text-text-muted dark:bg-white/[0.04]">
                                                                    <tr><th class="px-3 py-2 font-medium">"Reset"</th><th class="px-3 py-2 font-medium">"Left"</th><th class="px-3 py-2 font-medium">"Refills"</th><th class="px-3 py-2 font-medium">"Use By"</th><th class="px-3 py-2 font-medium">"Remaining"</th></tr>
                                                                </thead>
                                                                <tbody>
                                                                    {CLAUDE_GRANTS.iter().map(|(label, left, total, clears, use_by, hours, status)| { let label = *label; let clears = *clears; let use_by = *use_by; let status = *status; view! {
                                                                        <tr class="border-t border-black/5 dark:border-white/5">
                                                                            <td class="px-3 py-2"><div class="text-text-primary">{label}</div><span class="mt-1 inline-block rounded-full bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary">{status}</span></td>
                                                                            <td class="whitespace-nowrap px-3 py-2 font-medium tabular-nums text-text-primary">{format!("{} / {}", left, total)}</td>
                                                                            <td class="px-3 py-2 text-text-muted">{clears}</td>
                                                                            <td class="px-3 py-2 text-text-primary">{use_by}</td>
                                                                            <td class="whitespace-nowrap px-3 py-2 font-medium text-text-primary">{fmt_ago_hours(*hours)}</td>
                                                                        </tr>
                                                                    }}).collect_view()}
                                                                </tbody>
                                                            </table>
                                                        </div>
                                                    </div>
                                                }.into_any()
                                            } else {
                                                view! {
                                                    <div class="space-y-3">
                                                        <div class="flex items-center justify-between rounded-xl border border-border bg-surface-2 px-3 py-2 text-xs text-text-muted">
                                                            <span>"2 reset credits"</span>
                                                            <span>"1 available"</span>
                                                        </div>
                                                        <div class="overflow-x-auto rounded-xl border border-black/10 dark:border-white/10">
                                                            <table class="w-full min-w-[560px] text-left text-sm">
                                                                <thead class="bg-black/[0.03] text-xs uppercase tracking-wide text-text-muted dark:bg-white/[0.04]">
                                                                    <tr><th class="px-3 py-2 font-medium">"Status"</th><th class="px-3 py-2 font-medium">"Granted At"</th><th class="px-3 py-2 font-medium">"Expires At"</th><th class="px-3 py-2 font-medium">"Remaining"</th></tr>
                                                                </thead>
                                                                <tbody>
                                                                    {CODEX_CREDITS.iter().map(|(status, granted, expires, hours)| { let status = *status; let granted = *granted; let expires = *expires; view! {
                                                                        <tr class="border-t border-black/5 dark:border-white/5">
                                                                            <td class="px-3 py-2"><span class="rounded-full bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary">{status}</span></td>
                                                                            <td class="px-3 py-2 text-text-muted">{granted}</td>
                                                                            <td class="px-3 py-2 text-text-primary">{expires}</td>
                                                                            <td class="whitespace-nowrap px-3 py-2 font-medium text-text-primary">{fmt_ago_hours(*hours)}</td>
                                                                        </tr>
                                                                    }}).collect_view()}
                                                                </tbody>
                                                            </table>
                                                        </div>
                                                    </div>
                                                }.into_any()
                                            }}
                                        </div>
                                    </div>
                                </div>
                            }
                        })}

                        <Modal open=Signal::derive(move || cred_conn.get().is_some()) title="Control Key".to_string() size=super::ModalSize::Sm
                            on_close=Callback::new(move |_| set_cred_conn.set(None))>
                            <div class="space-y-3">
                                <p class="text-xs leading-relaxed text-text-muted">
                                    "Quota needs the Control Key (vela_ctrl_...), which the web console never shows. Sign in on the provider page to get it automatically, or paste a key you already have."
                                </p>
                                <TextInput label="Control Key".to_string() value=cred_key input_type="password".to_string()
                                    placeholder="vela_ctrl_...".to_string() required=true
                                    on_input=Callback::new(move |v: String| set_cred_key.set(v)) />
                                <TextInput label="Workspace ID".to_string() value=cred_ws
                                    placeholder="c9cvnjeqq8watiii2r7p3k6g".to_string()
                                    hint="Optional. Only needed when this Control Key can see more than one workspace.".to_string()
                                    on_input=Callback::new(move |v: String| set_cred_ws.set(v)) />
                                {move || if !cred_error.get().is_empty() { Some(view! { <p class="text-xs text-red-500">{move || cred_error.get()}</p> }) } else { None }}
                                <a href="/dashboard/providers/opendesign-go" target="_blank" rel="noopener noreferrer" class="inline-flex items-center gap-1 text-xs text-primary hover:underline">
                                    "Open provider page to sign in"
                                    <span class="material-symbols-outlined text-[14px]">"open_in_new"</span>
                                </a>
                            </div>
                            <div class="flex items-center justify-end gap-2 pt-4">
                                <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_cred_conn.set(None))>"Cancel"</Btn>
                                <Btn on_click=Callback::new(move |_| {
                                    if cred_key.get().trim().is_empty() {
                                        set_cred_error.set("Control Key is required.".to_string());
                                    } else if cred_ws.get().trim().is_empty() {
                                        set_cred_error.set(String::new());
                                        // ponytail: credential save non-operasional di slice statis — tidak ada fetch, tidak ada sukses palsu.
                                        set_cred_conn.set(None);
                                    } else {
                                        set_cred_conn.set(None);
                                    }
                                })>"Save"</Btn>
                            </div>
                        </Modal>

                        <Modal open=Signal::derive(move || edit_conn.get().is_some()) title="Edit Connection".to_string()
                            on_close=Callback::new(move |_| set_edit_conn.set(None))>
                            <div class="flex flex-col gap-3">
                                <p class="text-sm text-text-muted">
                                    {move || {
                                        let list = conns.get();
                                        let id = edit_conn.get().unwrap_or_default();
                                        list.iter().find(|c| c.id == id).map(|c| format!("{} — {}", provider_label(&c.provider), conn_label(c).unwrap_or_else(|| c.id.clone()))).unwrap_or_default()
                                    }}
                                </p>
                                <p class="text-sm text-text-muted">"Connection editing is not available in this static preview."</p>
                                <div class="flex gap-2">
                                    <Btn class="w-full" on_click=Callback::new(move |_| {
                                        // ponytail: EditConnectionModal shared belum terport — save non-operasional, modal ditutup tanpa fetch.
                                        set_edit_conn.set(None);
                                    })>"Save"</Btn>
                                    <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_edit_conn.set(None))>"Cancel"</Btn>
                                </div>
                            </div>
                        </Modal>

                        <Modal open=Signal::derive(move || schedule_conn.get().is_some()) title="Auto-ping Schedule".to_string()
                            on_close=Callback::new(move |_| set_schedule_conn.set(None))>
                            <div class="flex flex-col gap-3">
                                <p class="text-sm text-text-muted">
                                    {move || {
                                        let list = conns.get();
                                        let id = schedule_conn.get().unwrap_or_default();
                                        list.iter().find(|c| c.id == id).map(|c| format!("{} — {}", provider_label(&c.provider), conn_label(c).unwrap_or_else(|| c.id.clone()))).unwrap_or_default()
                                    }}
                                </p>
                                <p class="text-sm text-text-muted">"Auto-ping configuration is not available in this static preview."</p>
                                <div class="flex gap-2">
                                    <Btn class="w-full" on_click=Callback::new(move |_| {
                                        // ponytail: AutoPingScheduleModal shared belum terport — save non-operasional.
                                        set_schedule_conn.set(None);
                                    })>"Save"</Btn>
                                    <Btn variant=BtnVariant::Ghost class="w-full" on_click=Callback::new(move |_| set_schedule_conn.set(None))>"Cancel"</Btn>
                                </div>
                            </div>
                        </Modal>
                    </div>
                }.into_any())
            }
        }}
    }
}
