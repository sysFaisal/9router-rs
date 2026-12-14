// ponytail: port 1:1 dari src/shared/components/NoAuthProxyCard.vue, ProviderInfoCard.vue, RequestLogger.vue, UsageStats.vue, AzureDeploymentPoolFields.vue, Footer.vue, dan ThemeProvider.vue. Avatar.vue sudah terport di L2 (shared/avatar.rs) — tidak dibuat ulang di sini. Save/proxy config, polling request-log, dan fetch/SSE usage asal semuanya dibuat no-op/lokal di mode statis: tidak ada jaringan, tidak ada polling, tidak ada penyimpanan kredensial, tidak ada sukses palsu; data hanya dari props/preview lokal berponytail. UsageStats memakai subkomponen dashboard usage yang sudah terport sebagai tampilan statis lokal (bukan impor file halaman dashboard) karena port halaman tidak mengekspor komponen reusable; struktur template Vue asal dipertahankan.
use leptos::prelude::*;

use super::badge::{Badge, BadgeSize, BadgeVariant};
use super::card::{Card, CardPadding};
use super::input::Input;
use super::segmented_control::{SegmentedControl, SegmentedOption};
use super::select::{Select, SelectOption};
use super::toggle::{Toggle, ToggleSize};

// ---------------------------------------------------------------------------
// Helpers bersama (setara fmt/fmtTime di UsageTable.vue, dipertahankan lokal)
// ---------------------------------------------------------------------------

fn fmt_int(n: i64) -> String {
    let s = n.abs().to_string();
    let neg = n < 0;
    let mut out = String::new();
    let mut group = 0;
    for ch in s.chars().rev() {
        if group == 3 {
            out.push(',');
            group = 0;
        }
        out.push(ch);
        group += 1;
    }
    let rev: String = out.chars().rev().collect();
    if neg {
        format!("-{rev}")
    } else {
        rev
    }
}

fn fmt_cost(n: f64) -> String {
    format!("${n:.2}")
}

// ponytail: fmtTime asal menghitung selisih dari Date.now() sekali saat render — di mode statis teks dihitung sekali dari timestamp preview (tanpa interval/polling), bukan live; timestamp kosong = "Never" seperti asal.
fn fmt_time(iso: Option<&str>) -> String {
    let Some(iso) = iso.filter(|s| !s.is_empty()) else {
        return "Never".to_string();
    };
    // ponytail: parse ISO sederhana tanpa crate tanggal; diff dihitung dari "now" preview tetap (2026-12-14) agar tidak ada timer jaringan/polling dan render deterministik.
    let now_ms = 1_795_000_000_000i64; // 2026-12-06T08:23Z approx — hanya untuk label relatif preview
    let ts = parse_iso_ms(iso).unwrap_or(now_ms);
    let diff_mins = (now_ms - ts).div_euclid(60_000);
    if diff_mins < 1 {
        "Just now".to_string()
    } else if diff_mins < 60 {
        format!("{diff_mins}m ago")
    } else if diff_mins < 1440 {
        format!("{}h ago", diff_mins / 60)
    } else {
        iso[..iso.len().min(10)].to_string()
    }
}

fn parse_iso_ms(iso: &str) -> Option<i64> {
    // Format: 2026-12-14T10:12:00.000Z
    let parts: Vec<&str> = iso.split(['-', 'T', ':', '.']).collect();
    if parts.len() < 6 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let mo: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    let h: i64 = parts[3].parse().ok()?;
    let mi: i64 = parts[4].parse().ok()?;
    let sec_str = parts[5].trim_end_matches('Z');
    let s: i64 = sec_str.parse().ok()?;
    // days from civil (Howard Hinnant algorithm), epoch 1970-01-01
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + s * 1000)
}

// ponytail: TimeAgo asal me-refresh tiap 1 detik via interval — di slice statis teks dihitung sekali saat render (tanpa interval/polling), tidak seolah live.
fn time_ago(timestamp: &str) -> String {
    let now_ms = 1_795_000_000_000i64;
    let ts = parse_iso_ms(timestamp).unwrap_or(now_ms);
    let diff = (now_ms - ts).div_euclid(1000);
    if diff < 60 {
        format!("{diff}s ago")
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

// ---------------------------------------------------------------------------
// NoAuthProxyCard
// ---------------------------------------------------------------------------

pub const NONE_PROXY_POOL_VALUE: &str = "__none__";

/// Pool proxy (setara item `proxyPools` Vue).
#[derive(Clone, Debug, Default)]
pub struct ProxyPoolPreview {
    pub id: String,
    pub name: String,
}

/// Perubahan NoAuthProxyCard (setara objek emit `change` Vue).
#[derive(Clone, Debug)]
pub struct NoAuthProxyChange {
    pub provider_id: String,
    pub proxy_pool_id: String,
    pub rotate_strategy: String,
}

/// Port NoAuthProxyCard.vue: kartu provider tanpa auth + pilihan proxy pool/rotasi.
///
/// Props: `provider_id` dipertahankan untuk parity API asal, `proxy_pools`,
/// `proxy_pool_id`/`rotate_strategy` sebagai signal + `on_change` emit lokal.
#[component]
pub fn NoAuthProxyCard(
    #[prop(into)] provider_id: String,
    #[prop(optional)] proxy_pools: Vec<ProxyPoolPreview>,
    #[prop(into)] proxy_pool_id: Signal<String>,
    #[prop(into)] rotate_strategy: Signal<String>,
    /// Emit perubahan (setara `update:proxyPoolId` + `update:rotateStrategy` + `change` Vue).
    #[prop(optional)]
    on_change: Option<Callback<NoAuthProxyChange>>,
    #[prop(optional)] on_pool_id_change: Option<Callback<String>>,
    #[prop(optional)] on_strategy_change: Option<Callback<String>>,
) -> impl IntoView {
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    let preview_pools: Vec<ProxyPoolPreview> = Vec::new();
    let pools = if proxy_pools.is_empty() {
        preview_pools.clone()
    } else {
        proxy_pools.clone()
    };
    let can_rotate = pools.len() >= 2;
    let pool_options: Vec<SelectOption> =
        std::iter::once(SelectOption::new(NONE_PROXY_POOL_VALUE, "None (direct)"))
            .chain(
                pools
                    .iter()
                    .map(|p| SelectOption::new(p.id.clone(), p.name.clone())),
            )
            .collect();

    let on_change_for_pool = on_change.clone();
    let on_strategy_for_pool = on_strategy_change.clone();
    let handle_pool = {
        let provider_id = provider_id.clone();
        let strat_for_pool = rotate_strategy.clone();
        Callback::new(move |new_pool: String| {
            // ponytail: save asal fetch /api/settings -> no-op lokal; tanpa jaringan, tanpa toast sukses palsu (flash "Saved" asal tidak ditampilkan). Perubahan hanya emit ke pemanggil.
            if let Some(cb) = &on_pool_id_change {
                cb.run(new_pool.clone());
            }
            if let Some(cb) = &on_strategy_for_pool {
                cb.run(strat_for_pool.get_untracked());
            }
            if let Some(cb) = &on_change_for_pool {
                cb.run(NoAuthProxyChange {
                    provider_id: provider_id.clone(),
                    proxy_pool_id: new_pool,
                    rotate_strategy: strat_for_pool.get_untracked(),
                });
            }
        })
    };

    view! {
        <Card>
            <div class="flex items-center gap-3 mb-4">
                <div class="inline-flex items-center justify-center w-10 h-10 rounded-full bg-green-500/10 text-green-500">
                    <span class="material-symbols-outlined text-[20px]">"lock_open"</span>
                </div>
                <div class="flex-1">
                    <p class="text-sm font-medium">"No authentication required"</p>
                    <p class="text-xs text-text-muted">"This provider is ready to use. Optionally route requests through a proxy pool to bypass IP-based limits."</p>
                </div>
            </div>

            {move || {
                let is_rotation = rotate_strategy.get() != "none";
                view! {
                    <>
                        <Select
                            label="Proxy Pool".to_string()
                            value=proxy_pool_id
                            options=pool_options.clone()
                            disabled=is_rotation
                            hint=is_rotation.then_some("Pool selector is ignored when rotation is active — all active pools are used.".to_string()).unwrap_or_default()
                            on_change=handle_pool
                        />
                        <div class="flex flex-col gap-2 mt-4">
                            <label class="text-sm font-medium text-text-main">"Rotation Strategy"</label>
                            <select
                                class="py-2 px-3 text-sm text-text-main bg-white dark:bg-white/5 border border-black/10 dark:border-white/10 rounded-md focus:ring-1 focus:ring-primary/30 focus:border-primary/50 focus:outline-none transition-all disabled:opacity-50"
                                prop:value=move || rotate_strategy.get()
                                on:change={
                                    let provider_id = provider_id.clone();
                                    let on_change2 = on_change;
                                    move |ev| {
                                        let new_strategy = event_target_value(&ev);
                                        if let Some(cb) = on_strategy_change {
                                            cb.run(new_strategy.clone());
                                        }
                                        if let Some(cb) = on_change2 {
                                            cb.run(NoAuthProxyChange {
                                                provider_id: provider_id.clone(),
                                                proxy_pool_id: proxy_pool_id.get_untracked(),
                                                rotate_strategy: new_strategy,
                                            });
                                        }
                                    }
                                }
                            >
                                <option value="none">"None (single pool)"</option>
                                <option value="round-robin" disabled=!can_rotate>"Round-robin"</option>
                                <option value="random" disabled=!can_rotate>"Random"</option>
                            </select>
                            <p class="text-xs text-text-muted">
                                {if !can_rotate {
                                    "Need at least 2 active proxy pools for rotation.".to_string()
                                } else if is_rotation && rotate_strategy.get() == "round-robin" {
                                    format!("Rotating through all {} active pools in order. State is in-memory (resets on restart).", pools.len())
                                } else if is_rotation {
                                    format!("Picking a random pool from {} active pools each request.", pools.len())
                                } else {
                                    "Uses the selected pool above. Set to Round-robin or Random to rotate across all active pools.".to_string()
                                }}
                            </p>
                        </div>
                    </>
                }
            }}
        </Card>
    }
}

// ---------------------------------------------------------------------------
// ProviderInfoCard
// ---------------------------------------------------------------------------

/// Konfigurasi provider (setara prop `config` Vue; nilai string/float/int umum).
#[derive(Clone, Debug, Default)]
pub struct ProviderConfigPreview {
    pub mode: Option<String>,
    pub default_model: Option<String>,
    pub base_url: Option<String>,
    pub cost_per_query: Option<f64>,
    pub pricing_url: Option<String>,
    pub free_tier: Option<String>,
    pub free_monthly_quota: Option<i64>,
    pub search_types: Option<Vec<String>>,
    pub formats: Option<Vec<String>>,
    pub max_max_results: Option<i64>,
    pub max_characters: Option<i64>,
}

/// Info provider (setara prop `provider` Vue).
#[derive(Clone, Debug, Default)]
pub struct ProviderMetaPreview {
    pub api_key_url: Option<String>,
    pub website: Option<String>,
    pub notice_text: Option<String>,
}

struct InfoRow {
    label: &'static str,
    value: String,
    raw: String,
    is_link: bool,
    mono: bool,
}

fn present(v: &Option<String>) -> Option<String> {
    v.as_ref().filter(|s| !s.is_empty()).cloned()
}

/// Port ProviderInfoCard.vue: kartu info provider (hanya field yang relevan, dari props).
#[component]
pub fn ProviderInfoCard(
    #[prop(optional)] config: Option<ProviderConfigPreview>,
    #[prop(optional)] provider: Option<ProviderMetaPreview>,
    #[prop(default = "Provider Info".to_string(), into)] title: String,
) -> impl IntoView {
    let Some(cfg) = config else {
        return view! { <span class="hidden" /> }.into_any();
    };
    let mut rows: Vec<InfoRow> = Vec::new();
    if let Some(v) = present(&cfg.mode) {
        rows.push(InfoRow {
            label: "Mode",
            value: v.clone(),
            raw: v,
            is_link: false,
            mono: false,
        });
    }
    if let Some(v) = present(&cfg.default_model) {
        rows.push(InfoRow {
            label: "Model",
            value: v.clone(),
            raw: v,
            is_link: false,
            mono: true,
        });
    }
    if let Some(v) = present(&cfg.base_url) {
        rows.push(InfoRow {
            label: "Endpoint",
            value: v.clone(),
            raw: v,
            is_link: true,
            mono: true,
        });
    }
    if let Some(c) = cfg.cost_per_query {
        let value = if c == 0.0 {
            "Free".to_string()
        } else {
            format!("${c:.4}")
        };
        rows.push(InfoRow {
            label: "Cost / call",
            value,
            raw: String::new(),
            is_link: false,
            mono: false,
        });
    }
    if let Some(v) = present(&cfg.pricing_url) {
        rows.push(InfoRow {
            label: "Pricing",
            value: "View pricing".to_string(),
            raw: v,
            is_link: true,
            mono: false,
        });
    }
    if let Some(v) = present(&cfg.free_tier) {
        rows.push(InfoRow {
            label: "Free tier",
            value: v.clone(),
            raw: v,
            is_link: false,
            mono: false,
        });
    }
    if let Some(q) = cfg.free_monthly_quota {
        let value = if q == 0 {
            "—".to_string()
        } else if q >= 999999 {
            "Unlimited".to_string()
        } else {
            format!("{} / mo", fmt_int(q))
        };
        rows.push(InfoRow {
            label: "Free quota",
            value,
            raw: String::new(),
            is_link: false,
            mono: false,
        });
    }
    if let Some(v) = &cfg.search_types {
        if !v.is_empty() {
            rows.push(InfoRow {
                label: "Types",
                value: v.join(", "),
                raw: String::new(),
                is_link: false,
                mono: false,
            });
        }
    }
    if let Some(v) = &cfg.formats {
        if !v.is_empty() {
            rows.push(InfoRow {
                label: "Formats",
                value: v.join(", "),
                raw: String::new(),
                is_link: false,
                mono: false,
            });
        }
    }
    if let Some(v) = cfg.max_max_results {
        rows.push(InfoRow {
            label: "Max results",
            value: v.to_string(),
            raw: String::new(),
            is_link: false,
            mono: false,
        });
    }
    if let Some(v) = cfg.max_characters {
        rows.push(InfoRow {
            label: "Max chars",
            value: fmt_int(v),
            raw: String::new(),
            is_link: false,
            mono: false,
        });
    }

    let signup_url = provider
        .as_ref()
        .and_then(|p| present(&p.api_key_url).or_else(|| present(&p.website)));
    let notice_text = provider.as_ref().and_then(|p| present(&p.notice_text));

    view! {
        <Card>
            <div class="flex items-center justify-between mb-3">
                <h2 class="text-lg font-semibold">{title}</h2>
                {signup_url.map(|url| view! {
                    <a
                        href=url.clone()
                        target="_blank"
                        rel="noopener noreferrer"
                        class="text-xs text-primary hover:underline inline-flex items-center gap-1"
                    >
                        <span class="material-symbols-outlined text-sm">"open_in_new"</span>
                        "Get API Key"
                    </a>
                })}
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-x-6 gap-y-2">
                {rows.into_iter().map(|r| {
                    if r.is_link {
                        view! {
                            <div class="flex items-center gap-3 min-w-0">
                                <span class="text-xs text-text-muted w-28 shrink-0">{r.label}</span>
                                <a
                                    href=r.raw.clone()
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    class=format!("text-sm text-primary hover:underline truncate{}", if r.mono { " font-mono" } else { "" })
                                >
                                    {r.value}
                                </a>
                            </div>
                        }
                        .into_any()
                    } else {
                        view! {
                            <div class="flex items-center gap-3 min-w-0">
                                <span class="text-xs text-text-muted w-28 shrink-0">{r.label}</span>
                                <span class=format!("text-sm text-text-main truncate{}", if r.mono { " font-mono" } else { "" })>{r.value}</span>
                            </div>
                        }
                        .into_any()
                    }
                }).collect_view()}
                {notice_text.map(|t| view! {
                    <div class="flex items-start gap-3 min-w-0 sm:col-span-2">
                        <span class="text-xs text-text-muted w-28 shrink-0 mt-0.5">"Notice"</span>
                        <span class="text-sm text-text-main leading-relaxed">{t}</span>
                    </div>
                })}
            </div>
        </Card>
    }
    .into_any()
}

// ---------------------------------------------------------------------------
// RequestLogger
// ---------------------------------------------------------------------------

/// Port RequestLogger.vue: tabel log request statis (props/preview saja).
///
/// Props: `logs` opsional (string `" | "`-terpisah seperti asal; absen = preview
/// kosong), `loading`. Toggle Auto Refresh hanya state lokal.
#[component]
pub fn RequestLogger(
    #[prop(optional)] logs: Option<Vec<String>>,
    #[prop(default = false)] loading: bool,
) -> impl IntoView {
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    let preview_logs: Vec<String> = Vec::new();
    // ponytail: tanpa polling/fetch; toggle hanya state lokal, tidak memicu jaringan.
    let (auto_refresh, set_auto_refresh) = signal(true);
    let display: Vec<String> = match &logs {
        Some(l) => l.clone(),
        None => preview_logs,
    };
    let parsed: Vec<Vec<String>> = display
        .iter()
        .filter_map(|log| {
            let parts: Vec<String> = log.split(" | ").map(|s| s.to_string()).collect();
            if parts.len() < 7 {
                None
            } else {
                Some(parts)
            }
        })
        .collect();
    let is_loading = loading;
    let show_table = !parsed.is_empty();
    let show_loading = is_loading && display.is_empty();
    let empty_hint = !show_loading && !show_table;

    let status_class = |status: &str| -> &'static str {
        if status.contains("OK") {
            "text-success"
        } else if status.contains("FAILED") {
            "text-error"
        } else {
            "text-primary animate-pulse"
        }
    };

    view! {
        <div class="flex flex-col gap-4">
            <div class="flex items-center justify-between">
                <h2 class="text-xl font-semibold">"Request Logs"</h2>
                <div class="flex items-center gap-2">
                    // ponytail: tanpa polling; toggle hanya state lokal, tidak memicu fetch.
                    <Toggle
                        checked=auto_refresh
                        size=ToggleSize::Sm
                        label="Auto Refresh (3s)".to_string()
                        display_label="Auto Refresh (3s)".to_string()
                        on_change=Callback::new(move |v: bool| set_auto_refresh.set(v))
                    />
                </div>
            </div>

            <Card class="overflow-hidden bg-surface-2".to_string() padding=CardPadding::None>
                <div class="p-0 overflow-x-auto max-h-[600px] overflow-y-auto font-mono text-xs">
                    {show_loading.then(|| view! {
                        <div class="p-8 text-center text-text-muted">"Loading logs..."</div>
                    })}
                    {empty_hint.then(|| view! {
                        <div class="p-8 text-center text-text-muted">"No logs recorded yet."</div>
                    })}
                    {show_table.then(|| view! {
                        <table class="w-full text-left border-collapse whitespace-nowrap">
                            <thead class="sticky top-0 bg-surface-2 border-b border-border z-10">
                                <tr>
                                    <th class="px-3 py-2 border-r border-border">"DateTime"</th>
                                    <th class="px-3 py-2 border-r border-border">"Model"</th>
                                    <th class="px-3 py-2 border-r border-border">"Provider"</th>
                                    <th class="px-3 py-2 border-r border-border">"Account"</th>
                                    <th class="px-3 py-2 border-r border-border">"In"</th>
                                    <th class="px-3 py-2 border-r border-border">"Out"</th>
                                    <th class="px-3 py-2">"Status"</th>
                                </tr>
                            </thead>
                            <tbody class="divide-y divide-border/50">
                                {parsed.iter().map(|parts| {
                                    let pending = parts[6].contains("PENDING");
                                    let status_cls = status_class(&parts[6]);
                                    view! {
                                        <tr class=format!("hover:bg-primary/5 transition-colors{}", if pending { " bg-primary/5" } else { "" })>
                                            <td class="px-3 py-1.5 border-r border-border text-text-muted">{parts[0].clone()}</td>
                                            <td class="px-3 py-1.5 border-r border-border font-medium">{parts[1].clone()}</td>
                                            <td class="px-3 py-1.5 border-r border-border">
                                                <span class="px-1.5 py-0.5 rounded bg-surface-2 border border-border text-[10px] uppercase font-bold">{parts[2].clone()}</span>
                                            </td>
                                            <td class="px-3 py-1.5 border-r border-border truncate max-w-[150px]" title=parts[3].clone()>{parts[3].clone()}</td>
                                            <td class="px-3 py-1.5 border-r border-border text-right text-primary">{parts[4].clone()}</td>
                                            <td class="px-3 py-1.5 border-r border-border text-right text-success">{parts[5].clone()}</td>
                                            <td class=format!("px-3 py-1.5 font-bold {status_cls}")>{parts[6].clone()}</td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table>
                    })}
                </div>
            </Card>
            <div class="text-[10px] text-text-muted italic">"Logs are loaded from the request history database."</div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// AzureDeploymentPoolFields
// ---------------------------------------------------------------------------

/// Data Azure deployment (setara prop `data` Vue).
#[derive(Clone, Debug, Default)]
pub struct AzureDeploymentData {
    pub deployment_mode: String,
    pub deployment_names: String,
}

/// Port AzureDeploymentPoolFields.vue: Select routing + Input nama deployment saat pool.
#[component]
pub fn AzureDeploymentPoolFields(
    /// Data saat ini. Dibaca sekali saat render; perubahan dilaporkan lewat `on_change`.
    #[prop(into)]
    data: Signal<AzureDeploymentData>,
    /// Dipanggil dengan objek data baru (setara `onChange` + emit `change`/`update:data` Vue).
    #[prop(optional)]
    on_change: Option<Callback<AzureDeploymentData>>,
) -> impl IntoView {
    let initial = data.get_untracked();
    let (mode, set_mode) = signal(if initial.deployment_mode.is_empty() {
        "fixed".to_string()
    } else {
        initial.deployment_mode.clone()
    });
    let (names, set_names) = signal(initial.deployment_names.clone());
    let emit = on_change.clone();

    let options = vec![
        SelectOption::new("fixed", "Single deployment"),
        SelectOption::new("pool", "Deployment pool"),
    ];
    let base = data.get_untracked();

    view! {
        <div class="flex flex-col gap-4">
            <Select
                label="Deployment Routing".to_string()
                value=mode
                options=options
                on_change=Callback::new({
                    let emit = emit;
                    let base = base.clone();
                    move |v: String| {
                        set_mode.set(v.clone());
                        if let Some(cb) = emit {
                            cb.run(AzureDeploymentData { deployment_mode: v, deployment_names: base.deployment_names.clone() });
                        }
                    }
                })
            />
            {move || (mode.get() == "pool").then(|| view! {
                <Input
                    label="Deployment Names".to_string()
                    value=names
                    hint="Enter the Azure deployment names separated by commas.".to_string()
                    on_input=Callback::new({
                        let emit = emit;
                        move |v: String| {
                            set_names.set(v.clone());
                            if let Some(cb) = emit {
                                cb.run(AzureDeploymentData { deployment_mode: mode.get_untracked(), deployment_names: v });
                            }
                        }
                    })
                />
            })}
        </div>
    }
}

// ---------------------------------------------------------------------------
// Footer
// ---------------------------------------------------------------------------

const FOOTER_LINK_GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Product",
        &[
            ("Features", "#features"),
            ("Pricing", "#pricing"),
            ("Changelog", "#"),
        ],
    ),
    (
        "Resources",
        &[
            ("Documentation", "#"),
            ("API Reference", "#"),
            ("Help Center", "#"),
        ],
    ),
    (
        "Company",
        &[("About", "#"), ("Blog", "#"), ("Contact", "#")],
    ),
];

/// Port Footer.vue (shared): footer site dengan link statis.
#[component]
pub fn Footer() -> impl IntoView {
    // ponytail: APP_CONFIG.name asal = "9Router Proxy" — dipertahankan apa adanya.
    // ponytail: tahun asal new Date().getFullYear(); static preview memakai 2026 (sama seperti port landing).
    const APP_NAME: &str = "9Router Proxy";
    const YEAR: &str = "2026";
    view! {
        <footer class="bg-bg border-t border-border pt-16 pb-12">
            <div class="container mx-auto px-4 sm:px-6 lg:px-8">
                <div class="grid grid-cols-2 md:grid-cols-4 lg:grid-cols-5 gap-10 mb-12">
                    <div class="col-span-2 lg:col-span-2">
                        <div class="flex items-center gap-2 mb-6">
                            <div class="size-6 text-primary">
                                <svg class="w-full h-full" fill="currentColor" viewBox="0 0 48 48">
                                    <path
                                        clip-rule="evenodd"
                                        d="M12.0799 24L4 19.2479L9.95537 8.75216L18.04 13.4961L18.0446 4H29.9554L29.96 13.4961L38.0446 8.75216L44 19.2479L35.92 24L44 28.7521L38.0446 39.2479L29.96 34.5039L29.9554 44H18.0446L18.04 34.5039L9.95537 39.2479L4 28.7521L12.0799 24Z"
                                        fill-rule="evenodd"
                                    />
                                </svg>
                            </div>
                            <span class="text-xl font-bold text-text-main">{APP_NAME}</span>
                        </div>
                        <p class="text-text-muted mb-6 max-w-sm font-light">
                            "The unified interface for modern AI infrastructure. Secure, observable, and scalable."
                        </p>
                        <div class="flex gap-4">
                            <a href="#" class="text-gray-400 hover:text-primary transition-colors" aria-label="Twitter">
                                <svg class="w-5 h-5" fill="currentColor" viewBox="0 0 24 24">
                                    <path d="M22.46 6c-.77.35-1.6.58-2.46.69.88-.53 1.56-1.37 1.88-2.38-.83.5-1.75.85-2.72 1.05C18.37 4.5 17.26 4 16 4c-2.35 0-4.27 1.92-4.27 4.29 0 .34.04.67.11.98C8.28 9.09 5.11 7.38 3 4.79c-.37.63-.68.92-.68 1.05C18.37 4.5 17.26 4 16 4c-2.35 0-4.31 1.92-4.27 2.15 0 1.49.75 2.81 1.91 3.56-.71 0-1.37-.2-1.95-.5v.03c0 2.08 1.48 3.82 3.44 4.21a4.22 4.22 0 0 1-1.93.07 4.28 4.28 0 0 0 4 2.98 8.521 8.521 0 0 1-5.33 1.84c-.34 0-.68-.02-1.02-.06C3.44 20.29 5.7 21 8.12 21 16 21 20.33 14.46 20.33 8.79c0-.19 0-.37-.01-.56.84-.6 1.56-1.36 2.14-2.23z" />
                                </svg>
                            </a>
                            <a href="#" class="text-gray-400 hover:text-primary transition-colors" aria-label="GitHub">
                                <svg class="w-5 h-5" fill="currentColor" viewBox="0 0 24 24">
                                    <path d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0 .268.18.58.688.482A10.019 10.019 0 0 0 22 12.017C22 6.484 17.522 2 12 2z" />
                                </svg>
                            </a>
                        </div>
                    </div>

                    {FOOTER_LINK_GROUPS.iter().map(|(heading, links)| view! {
                        <div>
                            <h4 class="font-semibold text-text-main mb-4">{*heading}</h4>
                            <ul class="flex flex-col gap-3 text-sm text-text-muted font-light">
                                {links.iter().map(|(label, href)| view! {
                                    <li>
                                        <a href=*href class="hover:text-primary transition-colors">{*label}</a>
                                    </li>
                                }).collect_view()}
                            </ul>
                        </div>
                    }).collect_view()}
                </div>

                <div class="border-t border-border pt-8 flex flex-col md:flex-row justify-between items-center gap-4">
                    <p class="text-sm text-text-muted">{format!("© {YEAR} {APP_NAME} Inc. All rights reserved.")}</p>
                    <div class="flex gap-6 text-sm text-text-muted">
                        <a href="#" class="hover:text-primary transition-colors">"Privacy Policy"</a>
                        <a href="#" class="hover:text-primary transition-colors">"Terms of Service"</a>
                    </div>
                </div>
            </div>
        </footer>
    }
}

// ---------------------------------------------------------------------------
// ThemeProvider
// ---------------------------------------------------------------------------

/// Port ThemeProvider.vue: wrapper slot tema.
///
/// `initTheme` asal hanya membaca class `dark` di root dan memastikan sinkron
/// tampilan (tanpa jaringan); di port ini tidak ada side-effect karena store
/// tema belum terport — children dirender apa adanya.
/// // ponytail: initTheme lokal saja, tanpa side-effect jaringan; sinkronkan dengan store tema saat terport.
#[component]
pub fn ThemeProvider(children: Children) -> impl IntoView {
    children()
}

// ---------------------------------------------------------------------------
// UsageStats
// ---------------------------------------------------------------------------

/// Statistik provider (setara entri `byProvider` Vue).
#[derive(Clone, Debug, Default)]
pub struct ProviderStat {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub requests: i64,
    pub cost: f64,
}

/// Statistik model (setara entri `byModel` Vue).
#[derive(Clone, Debug, Default)]
pub struct ModelStat {
    pub raw_model: String,
    pub provider: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

/// Statistik akun (setara entri `byAccount` Vue).
#[derive(Clone, Debug, Default)]
pub struct AccountStat {
    pub raw_model: String,
    pub provider: String,
    pub account_name: String,
    pub connection_id: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

/// Statistik API key (setara entri `byApiKey` Vue).
#[derive(Clone, Debug, Default)]
pub struct ApiKeyStat {
    pub key_name: String,
    pub api_key_masked: String,
    pub raw_model: String,
    pub provider: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

/// Statistik endpoint (setara entri `byEndpoint` Vue).
#[derive(Clone, Debug, Default)]
pub struct EndpointStat {
    pub endpoint: String,
    pub raw_model: String,
    pub provider: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_tokens: i64,
    pub cost: f64,
    pub last_used: Option<String>,
}

/// Request terbaru (setara entri `recentRequests` Vue).
#[derive(Clone, Debug, Default)]
pub struct RecentRequest {
    pub model: String,
    pub provider: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub status: String,
    pub timestamp: String,
}

/// Objek statistik lengkap (setara prop `stats` Vue).
#[derive(Clone, Debug, Default)]
pub struct UsageStatsData {
    pub total_requests: i64,
    pub total_prompt_tokens: i64,
    pub total_cached_tokens: i64,
    pub total_completion_tokens: i64,
    pub total_cost: f64,
    pub by_provider: Vec<(String, ProviderStat)>,
    pub by_model: Vec<ModelStat>,
    pub by_account: Vec<AccountStat>,
    pub by_api_key: Vec<ApiKeyStat>,
    pub by_endpoint: Vec<EndpointStat>,
    pub active_requests: Vec<String>,
    pub recent_requests: Vec<RecentRequest>,
    pub error_provider: String,
}

/// Provider untuk topology (setara entri `providers` Vue).
#[derive(Clone, Debug, Default)]
pub struct UsageProviderPreview {
    pub provider: String,
    pub name: String,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
fn preview_stats() -> UsageStatsData {
    UsageStatsData {
        total_requests: 12480,
        total_prompt_tokens: 8432000,
        total_cached_tokens: 2104900,
        total_completion_tokens: 1987600,
        total_cost: 42.18,
        by_provider: vec![
            (
                "claude".into(),
                ProviderStat {
                    prompt_tokens: 3210000,
                    completion_tokens: 842000,
                    requests: 1642,
                    cost: 21.4,
                },
            ),
            (
                "codex".into(),
                ProviderStat {
                    prompt_tokens: 2140000,
                    completion_tokens: 618000,
                    requests: 1187,
                    cost: 11.9,
                },
            ),
            (
                "gemini".into(),
                ProviderStat {
                    prompt_tokens: 1210000,
                    completion_tokens: 402000,
                    requests: 764,
                    cost: 4.6,
                },
            ),
            (
                "kiro".into(),
                ProviderStat {
                    prompt_tokens: 680000,
                    completion_tokens: 211000,
                    requests: 402,
                    cost: 2.8,
                },
            ),
            (
                "qwen".into(),
                ProviderStat {
                    prompt_tokens: 390000,
                    completion_tokens: 126000,
                    requests: 238,
                    cost: 1.48,
                },
            ),
        ],
        by_model: vec![
            ModelStat {
                raw_model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                requests: 612,
                prompt_tokens: 1820000,
                completion_tokens: 441000,
                cached_tokens: 640000,
                cost: 12.3,
                last_used: Some("2026-12-14T10:12:00.000Z".into()),
            },
            ModelStat {
                raw_model: "gpt-5-codex".into(),
                provider: "codex".into(),
                requests: 489,
                prompt_tokens: 1260000,
                completion_tokens: 358000,
                cached_tokens: 420000,
                cost: 9.1,
                last_used: Some("2026-12-14T09:24:00.000Z".into()),
            },
            ModelStat {
                raw_model: "gemini-2.5-pro".into(),
                provider: "gemini".into(),
                requests: 356,
                prompt_tokens: 940000,
                completion_tokens: 287000,
                cached_tokens: 180000,
                cost: 4.2,
                last_used: Some("2026-12-14T07:24:00.000Z".into()),
            },
            ModelStat {
                raw_model: "deepseek-v4-flash".into(),
                provider: "qwen".into(),
                requests: 274,
                prompt_tokens: 612000,
                completion_tokens: 173000,
                cached_tokens: 96000,
                cost: 1.1,
                last_used: Some("2026-12-14T04:24:00.000Z".into()),
            },
            ModelStat {
                raw_model: "claude-haiku-4-5".into(),
                provider: "claude".into(),
                requests: 198,
                prompt_tokens: 388000,
                completion_tokens: 118000,
                cached_tokens: 142000,
                cost: 0.9,
                last_used: Some("2026-12-14T01:24:00.000Z".into()),
            },
        ],
        by_account: vec![
            AccountStat {
                raw_model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                account_name: "claude-preview@example.com".into(),
                connection_id: "preview-claude-1".into(),
                requests: 420,
                prompt_tokens: 1240000,
                completion_tokens: 301000,
                cached_tokens: 440000,
                cost: 8.4,
                last_used: Some("2026-12-14T10:12:00.000Z".into()),
            },
            AccountStat {
                raw_model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                account_name: "claude-work@example.com".into(),
                connection_id: "preview-claude-2".into(),
                requests: 192,
                prompt_tokens: 580000,
                completion_tokens: 140000,
                cached_tokens: 200000,
                cost: 3.9,
                last_used: Some("2026-12-14T08:24:00.000Z".into()),
            },
            AccountStat {
                raw_model: "gpt-5-codex".into(),
                provider: "codex".into(),
                account_name: "Codex Preview".into(),
                connection_id: "preview-codex-1".into(),
                requests: 489,
                prompt_tokens: 1260000,
                completion_tokens: 358000,
                cached_tokens: 420000,
                cost: 9.1,
                last_used: Some("2026-12-14T09:24:00.000Z".into()),
            },
            AccountStat {
                raw_model: "gemini-2.5-pro".into(),
                provider: "gemini".into(),
                account_name: "Gemini Preview".into(),
                connection_id: "preview-gemini-1".into(),
                requests: 356,
                prompt_tokens: 940000,
                completion_tokens: 287000,
                cached_tokens: 180000,
                cost: 4.2,
                last_used: Some("2026-12-14T07:24:00.000Z".into()),
            },
        ],
        by_api_key: vec![
            ApiKeyStat {
                key_name: "Default Key".into(),
                api_key_masked: "sk-9ro••0001".into(),
                raw_model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                requests: 612,
                prompt_tokens: 1820000,
                completion_tokens: 441000,
                cached_tokens: 640000,
                cost: 12.3,
                last_used: Some("2026-12-14T10:12:00.000Z".into()),
            },
            ApiKeyStat {
                key_name: "Production Key".into(),
                api_key_masked: "sk-9ro••0002".into(),
                raw_model: "gpt-5-codex".into(),
                provider: "codex".into(),
                requests: 489,
                prompt_tokens: 1260000,
                completion_tokens: 358000,
                cached_tokens: 420000,
                cost: 9.1,
                last_used: Some("2026-12-14T10:18:00.000Z".into()),
            },
        ],
        by_endpoint: vec![
            EndpointStat {
                endpoint: "/v1/chat/completions".into(),
                raw_model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                requests: 612,
                prompt_tokens: 1820000,
                completion_tokens: 441000,
                cached_tokens: 640000,
                cost: 12.3,
                last_used: Some("2026-12-14T10:12:00.000Z".into()),
            },
            EndpointStat {
                endpoint: "/v1/responses".into(),
                raw_model: "gpt-5-codex".into(),
                provider: "codex".into(),
                requests: 489,
                prompt_tokens: 1260000,
                completion_tokens: 358000,
                cached_tokens: 420000,
                cost: 9.1,
                last_used: Some("2026-12-14T09:24:00.000Z".into()),
            },
            EndpointStat {
                endpoint: "/v1/messages".into(),
                raw_model: "gemini-2.5-pro".into(),
                provider: "gemini".into(),
                requests: 356,
                prompt_tokens: 940000,
                completion_tokens: 287000,
                cached_tokens: 180000,
                cost: 4.2,
                last_used: Some("2026-12-14T07:24:00.000Z".into()),
            },
        ],
        active_requests: vec!["claude".into(), "codex".into()],
        recent_requests: vec![
            RecentRequest {
                model: "claude-sonnet-4-5".into(),
                provider: "claude".into(),
                prompt_tokens: 18432,
                completion_tokens: 2048,
                status: "success".into(),
                timestamp: "2026-12-14T10:18:00.000Z".into(),
            },
            RecentRequest {
                model: "gpt-5-codex".into(),
                provider: "codex".into(),
                prompt_tokens: 9120,
                completion_tokens: 1344,
                status: "success".into(),
                timestamp: "2026-12-14T10:06:00.000Z".into(),
            },
            RecentRequest {
                model: "gemini-2.5-pro".into(),
                provider: "gemini".into(),
                prompt_tokens: 5120,
                completion_tokens: 0,
                status: "error".into(),
                timestamp: "2026-12-14T09:24:00.000Z".into(),
            },
            RecentRequest {
                model: "deepseek-v4-flash".into(),
                provider: "qwen".into(),
                prompt_tokens: 6340,
                completion_tokens: 812,
                status: "success".into(),
                timestamp: "2026-12-14T08:24:00.000Z".into(),
            },
        ],
        error_provider: String::new(),
    }
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
fn preview_providers() -> Vec<UsageProviderPreview> {
    vec![
        UsageProviderPreview {
            provider: "claude".into(),
            name: "Claude".into(),
        },
        UsageProviderPreview {
            provider: "codex".into(),
            name: "Codex".into(),
        },
        UsageProviderPreview {
            provider: "gemini".into(),
            name: "Gemini".into(),
        },
        UsageProviderPreview {
            provider: "kiro".into(),
            name: "Kiro".into(),
        },
        UsageProviderPreview {
            provider: "opencode".into(),
            name: "OpenCode".into(),
        },
    ]
}

const PERIOD_OPTIONS: &[(&str, &str)] = &[
    ("today", "Today"),
    ("24h", "24h"),
    ("7d", "7D"),
    ("30d", "30D"),
    ("60d", "60D"),
    ("all", "All"),
];

const TABLE_OPTIONS: &[(&str, &str)] = &[
    ("model", "Usage by Model"),
    ("account", "Usage by Account"),
    ("apiKey", "Usage by API Key"),
    ("endpoint", "Usage by Endpoint"),
];

fn period_options() -> Vec<SegmentedOption> {
    PERIOD_OPTIONS
        .iter()
        .map(|(v, l)| SegmentedOption::new(*v, *l))
        .collect()
}

fn overview_cards(stats: &UsageStatsData) -> impl IntoView {
    let cards: Vec<(&'static str, String, &'static str)> = vec![
        (
            "Total Requests",
            fmt_int(stats.total_requests),
            "text-text-main",
        ),
        (
            "Total Input Tokens",
            fmt_int(stats.total_prompt_tokens),
            "text-primary",
        ),
        (
            "Cached Tokens",
            fmt_int(stats.total_cached_tokens),
            "text-info",
        ),
        (
            "Output Tokens",
            fmt_int(stats.total_completion_tokens),
            "text-success",
        ),
        (
            "Est. Cost",
            format!("~{}", fmt_cost(stats.total_cost)),
            "text-warning",
        ),
    ];
    view! {
        <div class="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-5 sm:gap-4">
            {cards.into_iter().map(move |(label, value, cls)| view! {
                <Card padding=CardPadding::None class="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4".to_string()>
                    <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">{label}</span>
                    <span class=format!("w-full truncate text-lg font-bold tabular-nums xl:text-xl {cls}") title=value.clone()>{value.clone()}</span>
                    {(label == "Est. Cost").then(|| view! { <span class="text-[10px] text-text-muted">"Estimated, not actual billing"</span> })}
                </Card>
            }).collect_view()}
        </div>
    }
}

// ponytail: ProviderTopology/UsageChart/ProviderBarChart/TopModelsChart asal adalah sub-komponen dashboard usage (bukan shared); di port shared ini hanya dirender panel statis setara output preview mereka (topology sederhana + bar statis) — ganti dengan komponen dashboard saat koordinator mengekspor ulang. Fetch/SSE dilarang; semua dari preview/props.
fn provider_topology_static(
    providers: Vec<UsageProviderPreview>,
    active: Vec<String>,
    last_provider: String,
    error_provider: String,
) -> impl IntoView {
    view! {
        <Card class="flex min-w-0 flex-col overflow-hidden".to_string() padding=CardPadding::Sm>
            <div class="border-b border-border px-1 py-2 shrink-0">
                <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Provider Topology"</span>
            </div>
            <div class="flex flex-wrap gap-2 p-3">
                {providers.iter().map(|p| {
                    let is_active = active.iter().any(|a| a == &p.provider);
                    let is_error = !error_provider.is_empty() && error_provider == p.provider;
                    let is_last = last_provider == p.provider;
                    view! {
                        <span class=format!("inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium border {}", if is_error { "border-error/40 bg-error/10 text-error" } else if is_active { "border-primary/40 bg-primary/10 text-primary" } else if is_last { "border-border bg-surface-2 text-text-main" } else { "border-border bg-surface-2 text-text-muted" })>
                            <span class=format!("size-1.5 rounded-full {}", if is_error { "bg-error" } else if is_active { "bg-primary" } else { "bg-text-muted/50" }) />
                            {p.name.clone()}
                        </span>
                    }
                }).collect_view()}
            </div>
            <p class="px-3 pb-3 text-[11px] text-text-muted">"Static preview — topology flows from props/preview only."</p>
        </Card>
    }
}

fn usage_chart_static() -> impl IntoView {
    view! {
        <Card padding=CardPadding::Sm>
            <div class="flex items-center justify-between mb-2">
                <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Usage over time"</span>
                <Badge variant=BadgeVariant::Neutral size=BadgeSize::Sm>"Preview"</Badge>
            </div>
            <div class="flex h-32 items-end gap-1 px-2 pb-2" aria-hidden="true">
                {[42, 63, 51, 78, 66, 84, 72, 91, 68, 80, 75, 88].into_iter().map(|h| view! {
                    <div class="flex-1 rounded-t bg-primary/60" style=format!("height: {h}%") />
                }).collect_view()}
            </div>
            <p class="text-[11px] text-text-muted">"Static preview chart — no fetch/SSE in static mode."</p>
        </Card>
    }
}

fn provider_bar_static(by_provider: Vec<(String, ProviderStat)>) -> impl IntoView {
    let max_cost = by_provider
        .iter()
        .map(|(_, s)| s.cost)
        .fold(0.0f64, f64::max)
        .max(0.01);
    view! {
        <Card padding=CardPadding::Sm>
            <div class="border-b border-border px-1 py-2 mb-3">
                <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Usage by Provider"</span>
            </div>
            <div class="flex flex-col gap-2">
                {by_provider.iter().map(|(id, s)| {
                    let pct = (s.cost / max_cost * 100.0).round() as i64;
                    view! {
                        <div class="flex items-center gap-2 text-xs">
                            <span class="w-20 truncate text-text-muted">{id.clone()}</span>
                            <div class="flex-1 h-2 rounded-full bg-surface-2 overflow-hidden">
                                <div class="h-full bg-primary/70 rounded-full" style=format!("width: {pct}%") />
                            </div>
                            <span class="w-16 text-right tabular-nums">{fmt_cost(s.cost)}</span>
                        </div>
                    }
                }).collect_view()}
            </div>
        </Card>
    }
}

fn top_models_static(by_model: Vec<ModelStat>) -> impl IntoView {
    let mut top: Vec<ModelStat> = by_model;
    top.sort_by(|a, b| {
        b.cost
            .partial_cmp(&a.cost)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    top.truncate(5);
    view! {
        <Card padding=CardPadding::Sm>
            <div class="border-b border-border px-1 py-2 mb-3">
                <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Top Models"</span>
            </div>
            <div class="flex flex-col gap-1.5">
                {top.into_iter().map(|m| view! {
                    <div class="flex items-center justify-between gap-2 text-xs">
                        <span class="truncate font-mono" title=m.raw_model.clone()>{m.raw_model.clone()}</span>
                        <span class="shrink-0 tabular-nums text-warning">{fmt_cost(m.cost)}</span>
                    </div>
                }).collect_view()}
            </div>
        </Card>
    }
}

/// Port UsageStats.vue: orchestrator statistik reusable (period + overview + topology/recent + chart + tabel).
///
/// Props: `period`/`set_period`/`hide_period_selector`/`stats`/`providers`/`sort_by`/
/// `sort_order` setara Vue; emit lokal lewat callback `on_period_change`/`on_toggle_sort`.
/// Tanpa props, preview lokal kecil dipakai. Period/sort dipertahankan sebagai state lokal (tanpa router).
#[component]
pub fn UsageStats(
    /// Periode aktif terkontrol (absen = state lokal "today").
    #[prop(optional, into)]
    period: Option<Signal<String>>,
    #[prop(optional)] set_period: Option<Callback<String>>,
    #[prop(default = false)] hide_period_selector: bool,
    /// Data statistik (absen = preview lokal).
    #[prop(optional)]
    stats: Option<UsageStatsData>,
    /// Daftar provider (absen = preview lokal).
    #[prop(optional)]
    providers: Option<Vec<UsageProviderPreview>>,
    /// Urutan sort terkontrol (absen = state lokal).
    #[prop(optional, into)]
    sort_by: Option<Signal<String>>,
    #[prop(optional, into)] sort_order: Option<Signal<String>>,
    /// Emit `update:period`/`period-change` lokal.
    #[prop(optional)]
    on_period_change: Option<Callback<String>>,
    /// Emit `toggle-sort` lokal.
    #[prop(optional)]
    on_toggle_sort: Option<Callback<(String, String)>>,
) -> impl IntoView {
    let stats_data = stats.unwrap_or_else(preview_stats);
    let providers_data = providers.unwrap_or_else(preview_providers);
    let uncontrolled_period = period.is_none();
    let (period_local, set_period_local) = signal("today".to_string());
    let period_signal: Signal<String> = period.unwrap_or_else(|| period_local.into());
    let (table_view, set_table_view) = signal("model".to_string());
    let (view_mode, set_view_mode) = signal("costs".to_string());
    let (sort_by_local, set_sort_by_local) = signal("rawModel".to_string());
    let (sort_order_local, set_sort_order_local) = signal("asc".to_string());
    let has_controlled_sort = sort_by.is_some();
    let sort_by_signal: Signal<String> = sort_by.unwrap_or_else(|| sort_by_local.into());
    let sort_order_signal: Signal<String> = sort_order.unwrap_or_else(|| sort_order_local.into());

    let on_period = on_period_change;
    let set_period_prop = set_period;
    let period_change = Callback::new(move |v: String| {
        if let Some(cb) = &set_period_prop {
            cb.run(v.clone());
        }
        if uncontrolled_period {
            set_period_local.set(v.clone());
        }
        if let Some(cb) = &on_period {
            cb.run(v);
        }
    });

    let recent = stats_data.recent_requests.clone();
    let last_provider = recent
        .first()
        .map(|r| r.provider.clone())
        .unwrap_or_default();
    let active = stats_data.active_requests.clone();
    let error_provider = stats_data.error_provider.clone();

    let on_sort = on_toggle_sort;
    let toggle_sort = {
        let sort_by_signal = sort_by_signal.clone();
        let sort_order_signal = sort_order_signal.clone();
        Callback::new(move |field: String| {
            if !has_controlled_sort {
                if sort_by_signal.get_untracked() == field {
                    let next = if sort_order_signal.get_untracked() == "asc" {
                        "desc"
                    } else {
                        "asc"
                    };
                    set_sort_order_local.set(next.to_string());
                } else {
                    set_sort_by_local.set(field.clone());
                    set_sort_order_local.set("asc".to_string());
                }
            }
            if let Some(cb) = &on_sort {
                cb.run((table_view.get_untracked(), field));
            }
        })
    };

    let by_model = stats_data.by_model.clone();
    let by_account = stats_data.by_account.clone();
    let by_api_key = stats_data.by_api_key.clone();
    let by_endpoint = stats_data.by_endpoint.clone();
    let view_mode_sig = view_mode;
    let sort_by_sig = sort_by_signal;
    let sort_order_sig = sort_order_signal;

    view! {
        <div class="flex min-w-0 flex-col gap-6">
            {(!hide_period_selector).then(|| view! {
                <div class="flex w-full items-center gap-2 sm:w-auto sm:self-end">
                    <SegmentedControl
                        value=period_signal
                        options=period_options()
                        aria_label="Period".to_string()
                        class="grid flex-1 grid-cols-6 items-center gap-1 p-1 sm:flex sm:flex-none".to_string()
                        on_change=period_change
                    />
                </div>
            })}

            {overview_cards(&stats_data)}

            <div class="grid min-w-0 grid-cols-1 items-stretch gap-2 lg:grid-cols-[minmax(0,2fr)_minmax(280px,1fr)]">
                {provider_topology_static(providers_data.clone(), active.clone(), last_provider.clone(), error_provider.clone())}
                <Card class="flex min-w-0 flex-col overflow-hidden".to_string() padding=CardPadding::Sm>
                    <div class="border-b border-border px-1 py-2 shrink-0" style="height: 480px">
                        <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Recent Requests"</span>
                    </div>
                    {if recent.is_empty() {
                        view! { <div class="flex flex-1 items-center justify-center text-sm text-text-muted">"No requests yet."</div> }.into_any()
                    } else {
                        view! {
                            <div class="flex-1 overflow-y-auto">
                                <table class="w-full min-w-[300px] border-collapse text-xs">
                                    <thead class="sticky top-0 z-10 bg-bg">
                                        <tr class="border-b border-border">
                                            <th class="w-2 py-1.5 text-left font-semibold text-text-muted" />
                                            <th class="py-1.5 text-left font-semibold text-text-muted">"Model"</th>
                                            <th class="whitespace-nowrap py-1.5 text-right font-semibold text-text-muted">"In / Out"</th>
                                            <th class="py-1.5 text-right font-semibold text-text-muted">"When"</th>
                                        </tr>
                                    </thead>
                                    <tbody class="divide-y divide-border/50">
                                        {recent.clone().into_iter().map(|r| {
                                            let ok = r.status.is_empty() || r.status == "ok" || r.status == "success";
                                            view! {
                                                <tr class="transition-colors hover:bg-surface-2">
                                                    <td class="py-1.5">
                                                        <span class=format!("block h-1.5 w-1.5 rounded-full {}", if ok { "bg-success" } else { "bg-error" }) />
                                                    </td>
                                                    <td class="max-w-[120px] truncate py-1.5 font-mono" title=r.model.clone()>{r.model.clone()}</td>
                                                    <td class="whitespace-nowrap py-1.5 text-right">
                                                        <span class="text-primary">{format!("{}↑", fmt_int(r.prompt_tokens))}</span>
                                                        " "
                                                        <span class="text-success">{format!("{}↓", fmt_int(r.completion_tokens))}</span>
                                                    </td>
                                                    <td class="py-1.5 text-right text-text-muted whitespace-nowrap">{time_ago(&r.timestamp)}</td>
                                                </tr>
                                            }
                                        }).collect_view()}
                                    </tbody>
                                </table>
                            </div>
                        }
                        .into_any()
                    }}
                </Card>
            </div>

            {usage_chart_static()}

            {(!stats_data.by_provider.is_empty() || !stats_data.by_model.is_empty()).then(|| view! {
                <div class="grid min-w-0 grid-cols-1 gap-2 lg:grid-cols-2">
                    {provider_bar_static(stats_data.by_provider.clone())}
                    {top_models_static(by_model.clone())}
                </div>
            })}

            <div class="flex flex-col gap-3">
                <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                    <select
                        class="h-9 w-full cursor-pointer rounded-full px-3 text-sm font-medium text-text-main lg-inset outline-none transition-colors hover:bg-black/5 focus:ring-2 focus:ring-primary/30 dark:hover:bg-white/10 sm:w-auto"
                        prop:value=move || table_view.get()
                        on:change=move |ev| set_table_view.set(event_target_value(&ev))
                    >
                        {TABLE_OPTIONS.iter().map(|(v, l)| view! { <option value=*v>{*l}</option> }).collect_view()}
                    </select>
                    <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1 sm:flex">
                        <button
                            type="button"
                            aria-pressed=move || view_mode_sig.get() == "costs"
                            class=move || format!("px-3 py-1 rounded-full text-sm font-medium transition-colors {}", if view_mode_sig.get() == "costs" { "bg-primary text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                            on:click=move |_| set_view_mode.set("costs".to_string())
                        >
                            "Costs"
                        </button>
                        <button
                            type="button"
                            aria-pressed=move || view_mode_sig.get() == "tokens"
                            class=move || format!("px-3 py-1 rounded-full text-sm font-medium transition-colors {}", if view_mode_sig.get() == "tokens" { "bg-primary text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                            on:click=move |_| set_view_mode.set("tokens".to_string())
                        >
                            "Tokens"
                        </button>
                    </div>
                </div>

                {move || {
                    let view = table_view.get();
                    let by = sort_by_sig.get();
                    let order = sort_order_sig.get();
                    let mode_is_costs = view_mode_sig.get() == "costs";
                    match view.as_str() {
                        "account" => {
                            let mut rows: Vec<AccountStat> = by_account.clone();
                            sort_rows_account(&mut rows, &by, &order);
                            let rows_empty = rows.is_empty();
                            view! {
                                <div class="overflow-x-auto rounded-[18px] lg-surface">
                                    <table class="w-full text-sm border-collapse">
                                        <thead>
                                            <tr class="border-b border-border">
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("accountName".to_string())}>"Account"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("rawModel".to_string())}>"Model"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">"Provider"</th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("requests".to_string())}>"Requests"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("lastUsed".to_string())}>"Last"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">{if mode_is_costs { "Cost" } else { "Tokens" }}</th>
                                            </tr>
                                        </thead>
                                        <tbody class="divide-y divide-border/50">
                                            {rows.into_iter().map(|r| view! {
                                                <tr class="hover:bg-primary/5">
                                                    <td class="px-3 py-2.5" title=r.account_name.clone()>{r.account_name.clone()}</td>
                                                    <td class="px-3 py-2.5" title=r.raw_model.clone()>{r.raw_model.clone()}</td>
                                                    <td class="px-3 py-2.5"><Badge variant=BadgeVariant::Neutral size=BadgeSize::Sm>{r.provider.clone()}</Badge></td>
                                                    <td class="px-3 py-2.5 text-right">{fmt_int(r.requests)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{fmt_time(r.last_used.as_deref())}</td>
                                                    <td class="px-3 py-2.5 text-right">{value_cell(r.prompt_tokens, r.completion_tokens, r.cached_tokens, r.cost, mode_is_costs)}</td>
                                                </tr>
                                            }).collect_view()}
                                        </tbody>
                                    </table>
                                    {rows_empty.then(|| view! { <p class="p-6 text-center text-sm text-text-muted">"No account-specific usage recorded yet."</p> })}
                                </div>
                            }
                            .into_any()
                        }
                        "apiKey" => {
                            let mut rows: Vec<ApiKeyStat> = by_api_key.clone();
                            sort_rows_apikey(&mut rows, &by, &order);
                            let rows_empty = rows.is_empty();
                            view! {
                                <div class="overflow-x-auto rounded-[18px] lg-surface">
                                    <table class="w-full text-sm border-collapse">
                                        <thead>
                                            <tr class="border-b border-border">
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("keyName".to_string())}>"API Key Name"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("rawModel".to_string())}>"Model"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">"Provider"</th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("requests".to_string())}>"Requests"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("lastUsed".to_string())}>"Last"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">{if mode_is_costs { "Cost" } else { "Tokens" }}</th>
                                            </tr>
                                        </thead>
                                        <tbody class="divide-y divide-border/50">
                                            {rows.into_iter().map(|r| view! {
                                                <tr class="hover:bg-primary/5">
                                                    <td class="px-3 py-2.5 font-mono text-xs" title=r.api_key_masked.clone()>{r.api_key_masked.clone()}</td>
                                                    <td class="px-3 py-2.5" title=r.raw_model.clone()>{r.raw_model.clone()}</td>
                                                    <td class="px-3 py-2.5"><Badge variant=BadgeVariant::Neutral size=BadgeSize::Sm>{r.provider.clone()}</Badge></td>
                                                    <td class="px-3 py-2.5 text-right">{fmt_int(r.requests)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{fmt_time(r.last_used.as_deref())}</td>
                                                    <td class="px-3 py-2.5 text-right">{value_cell(r.prompt_tokens, r.completion_tokens, r.cached_tokens, r.cost, mode_is_costs)}</td>
                                                </tr>
                                            }).collect_view()}
                                        </tbody>
                                    </table>
                                    {rows_empty.then(|| view! { <p class="p-6 text-center text-sm text-text-muted">"No API key usage recorded yet."</p> })}
                                </div>
                            }
                            .into_any()
                        }
                        "endpoint" => {
                            let mut rows: Vec<EndpointStat> = by_endpoint.clone();
                            sort_rows_endpoint(&mut rows, &by, &order);
                            let rows_empty = rows.is_empty();
                            view! {
                                <div class="overflow-x-auto rounded-[18px] lg-surface">
                                    <table class="w-full text-sm border-collapse">
                                        <thead>
                                            <tr class="border-b border-border">
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("endpoint".to_string())}>"Endpoint"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("rawModel".to_string())}>"Model"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">"Provider"</th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("requests".to_string())}>"Requests"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("lastUsed".to_string())}>"Last"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">{if mode_is_costs { "Cost" } else { "Tokens" }}</th>
                                            </tr>
                                        </thead>
                                        <tbody class="divide-y divide-border/50">
                                            {rows.into_iter().map(|r| view! {
                                                <tr class="hover:bg-primary/5">
                                                    <td class="px-3 py-2.5 font-mono text-sm" title=r.endpoint.clone()>{r.endpoint.clone()}</td>
                                                    <td class="px-3 py-2.5" title=r.raw_model.clone()>{r.raw_model.clone()}</td>
                                                    <td class="px-3 py-2.5"><Badge variant=BadgeVariant::Neutral size=BadgeSize::Sm>{r.provider.clone()}</Badge></td>
                                                    <td class="px-3 py-2.5 text-right">{fmt_int(r.requests)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{fmt_time(r.last_used.as_deref())}</td>
                                                    <td class="px-3 py-2.5 text-right">{value_cell(r.prompt_tokens, r.completion_tokens, r.cached_tokens, r.cost, mode_is_costs)}</td>
                                                </tr>
                                            }).collect_view()}
                                        </tbody>
                                    </table>
                                    {rows_empty.then(|| view! { <p class="p-6 text-center text-sm text-text-muted">"No endpoint usage recorded yet."</p> })}
                                </div>
                            }
                            .into_any()
                        }
                        _ => {
                            let mut rows: Vec<ModelStat> = by_model.clone();
                            sort_rows_model(&mut rows, &by, &order);
                            let rows_empty = rows.is_empty();
                            view! {
                                <div class="overflow-x-auto rounded-[18px] lg-surface">
                                    <table class="w-full text-sm border-collapse">
                                        <thead>
                                            <tr class="border-b border-border">
                                                <th class="px-3 py-2.5 text-left">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("rawModel".to_string())}>"Model"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-left">"Provider"</th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("requests".to_string())}>"Requests"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">
                                                    <button type="button" class="font-semibold" on:click={let ts = toggle_sort.clone(); move |_| ts.run("lastUsed".to_string())}>"Last"</button>
                                                </th>
                                                <th class="px-3 py-2.5 text-right">{if mode_is_costs { "Cost" } else { "Tokens" }}</th>
                                            </tr>
                                        </thead>
                                        <tbody class="divide-y divide-border/50">
                                            {rows.into_iter().map(|r| view! {
                                                <tr class="hover:bg-primary/5">
                                                    <td class="px-3 py-2.5 font-medium" title=r.raw_model.clone()>{r.raw_model.clone()}</td>
                                                    <td class="px-3 py-2.5"><Badge variant=BadgeVariant::Neutral size=BadgeSize::Sm>{r.provider.clone()}</Badge></td>
                                                    <td class="px-3 py-2.5 text-right">{fmt_int(r.requests)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{fmt_time(r.last_used.as_deref())}</td>
                                                    <td class="px-3 py-2.5 text-right">{value_cell(r.prompt_tokens, r.completion_tokens, r.cached_tokens, r.cost, mode_is_costs)}</td>
                                                </tr>
                                            }).collect_view()}
                                        </tbody>
                                    </table>
                                    {rows_empty.then(|| view! { <p class="p-6 text-center text-sm text-text-muted">"No usage recorded yet."</p> })}
                                </div>
                            }
                            .into_any()
                        }
                    }
                }}
            </div>
        </div>
    }
}

fn value_cell(prompt: i64, completion: i64, cached: i64, cost: f64, costs_mode: bool) -> String {
    if costs_mode {
        fmt_cost(cost)
    } else {
        let total = prompt + completion;
        let _ = cached;
        fmt_int(total)
    }
}

fn cmp_str(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

fn sort_rows_model(rows: &mut [ModelStat], by: &str, order: &str) {
    let asc = order != "desc";
    rows.sort_by(|a, b| {
        let ord = match by {
            "requests" => a.requests.cmp(&b.requests),
            "lastUsed" => a
                .last_used
                .as_deref()
                .unwrap_or("")
                .cmp(b.last_used.as_deref().unwrap_or("")),
            "provider" => cmp_str(&a.provider, &b.provider),
            _ => cmp_str(&a.raw_model, &b.raw_model),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
}

fn sort_rows_account(rows: &mut [AccountStat], by: &str, order: &str) {
    let asc = order != "desc";
    rows.sort_by(|a, b| {
        let ord = match by {
            "requests" => a.requests.cmp(&b.requests),
            "lastUsed" => a
                .last_used
                .as_deref()
                .unwrap_or("")
                .cmp(b.last_used.as_deref().unwrap_or("")),
            "rawModel" => cmp_str(&a.raw_model, &b.raw_model),
            "provider" => cmp_str(&a.provider, &b.provider),
            _ => cmp_str(&a.account_name, &b.account_name),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
}

fn sort_rows_apikey(rows: &mut [ApiKeyStat], by: &str, order: &str) {
    let asc = order != "desc";
    rows.sort_by(|a, b| {
        let ord = match by {
            "requests" => a.requests.cmp(&b.requests),
            "lastUsed" => a
                .last_used
                .as_deref()
                .unwrap_or("")
                .cmp(b.last_used.as_deref().unwrap_or("")),
            "rawModel" => cmp_str(&a.raw_model, &b.raw_model),
            "provider" => cmp_str(&a.provider, &b.provider),
            _ => cmp_str(&a.key_name, &b.key_name),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
}

fn sort_rows_endpoint(rows: &mut [EndpointStat], by: &str, order: &str) {
    let asc = order != "desc";
    rows.sort_by(|a, b| {
        let ord = match by {
            "requests" => a.requests.cmp(&b.requests),
            "lastUsed" => a
                .last_used
                .as_deref()
                .unwrap_or("")
                .cmp(b.last_used.as_deref().unwrap_or("")),
            "rawModel" => cmp_str(&a.raw_model, &b.raw_model),
            "provider" => cmp_str(&a.provider, &b.provider),
            _ => cmp_str(&a.endpoint, &b.endpoint),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
}
