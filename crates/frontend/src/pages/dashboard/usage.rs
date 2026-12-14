//! Port statis dari `usage/page.vue` + `usage/components/*.vue` + shared UsageStats/RequestLogger.
//!
//! ponytail: logs dari request-details nyata dengan fallback preview; account hanya connectionId.
//! Sort/filter/paginasi/toggle chart tetap state lokal saja. RequestLogger digabung
//! lokal (tanpa polling). ProviderLimits tidak di-port: tidak dipakai usage/page.vue.
//! ProviderTopology digabung sebagai SVG statis setara (tanpa ReactFlow pan/zoom);
//! animasi particlenya dilewati (display statis). UsageChart/ProviderBarChart/
//! TopModelsChart digabung sebagai SVG/CSS setara tanpa library chart baru.
//! localStorage expanded UsageTable dilewati: expanded hanya signal lokal.

use leptos::prelude::*;

use super::{
    fmt_compact, fmt_cost, fmt_int, Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Pad,
    ProviderIconImg, Segmented, ToggleBtn,
};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PERIODS: &[(&str, &str)] = &[
    ("today", "Today"),
    ("24h", "24h"),
    ("7d", "7D"),
    ("30d", "30D"),
    ("60d", "60D"),
    ("all", "All"),
];
const TAB_OPTIONS: &[(&str, &str)] = &[("overview", "Overview"), ("details", "Details")];
const TABLE_OPTIONS: &[(&str, &str)] = &[
    ("model", "Usage by Model"),
    ("account", "Usage by Account"),
    ("apiKey", "Usage by API Key"),
    ("endpoint", "Usage by Endpoint"),
];

#[derive(Clone)]
struct ProviderStat {
    id: String,
    prompt: i64,
    completion: i64,
    requests: i64,
    cost: f64,
}
fn preview_by_provider() -> Vec<ProviderStat> {
    [
        ("claude", 3210000, 842000, 1642, 21.4),
        ("codex", 2140000, 618000, 1187, 11.9),
        ("gemini", 1210000, 402000, 764, 4.6),
        ("kiro", 680000, 211000, 402, 2.8),
        ("qwen", 390000, 126000, 238, 1.48),
    ]
    .into_iter()
    .map(|(id, prompt, completion, requests, cost)| ProviderStat {
        id: id.to_string(),
        prompt,
        completion,
        requests,
        cost,
    })
    .collect()
}

#[derive(Clone)]
struct ModelStat {
    raw_model: String,
    provider: String,
    requests: i64,
    prompt: i64,
    completion: i64,
    cached: i64,
    cost: f64,
    last_label: String,
}
fn preview_by_model() -> Vec<ModelStat> {
    [
        ("claude-sonnet-4-5", "claude", 612, 1820000, 441000, 640000, 12.3, "12m ago"),
        ("gpt-5-codex", "codex", 489, 1260000, 358000, 420000, 9.1, "1h ago"),
        ("gemini-2.5-pro", "gemini", 356, 940000, 287000, 180000, 4.2, "3h ago"),
        ("deepseek-v4-flash", "qwen", 274, 612000, 173000, 96000, 1.1, "6h ago"),
        ("claude-haiku-4-5", "claude", 198, 388000, 118000, 142000, 0.9, "9h ago"),
    ]
    .into_iter()
    .map(|(raw_model, provider, requests, prompt, completion, cached, cost, last_label)| ModelStat {
        raw_model: raw_model.to_string(),
        provider: provider.to_string(),
        requests,
        prompt,
        completion,
        cached,
        cost,
        last_label: last_label.to_string(),
    })
    .collect()
}

#[derive(Clone)]
struct AccountStat {
    account_name: String,
    raw_model: String,
    provider: String,
    requests: i64,
    prompt: i64,
    completion: i64,
    cached: i64,
    cost: f64,
    last_label: String,
}
fn preview_by_account() -> Vec<AccountStat> {
    [
        ("claude-preview@example.com", "claude-sonnet-4-5", "claude", 420, 1240000, 301000, 440000, 8.4, "12m ago"),
        ("claude-work@example.com", "claude-sonnet-4-5", "claude", 192, 580000, 140000, 200000, 3.9, "2h ago"),
        ("Codex Preview", "gpt-5-codex", "codex", 489, 1260000, 358000, 420000, 9.1, "1h ago"),
        ("Gemini Preview", "gemini-2.5-pro", "gemini", 356, 940000, 287000, 180000, 4.2, "3h ago"),
    ]
    .into_iter()
    .map(|(account_name, raw_model, provider, requests, prompt, completion, cached, cost, last_label)| AccountStat {
        account_name: account_name.to_string(),
        raw_model: raw_model.to_string(),
        provider: provider.to_string(),
        requests,
        prompt,
        completion,
        cached,
        cost,
        last_label: last_label.to_string(),
    })
    .collect()
}

#[derive(Clone)]
struct ApiKeyStat {
    key_name: String,
    masked: String,
    raw_model: String,
    provider: String,
    requests: i64,
    prompt: i64,
    completion: i64,
    cached: i64,
    cost: f64,
    last_label: String,
}
fn preview_by_apikey() -> Vec<ApiKeyStat> {
    [
        ("Default Key", "sk-9ro••0001", "claude-sonnet-4-5", "claude", 612, 1820000, 441000, 640000, 12.3, "12m ago"),
        ("Production Key", "sk-9ro••0002", "gpt-5-codex", "codex", 489, 1260000, 358000, 420000, 9.1, "1h ago"),
    ]
    .into_iter()
    .map(|(key_name, masked, raw_model, provider, requests, prompt, completion, cached, cost, last_label)| ApiKeyStat {
        key_name: key_name.to_string(),
        masked: masked.to_string(),
        raw_model: raw_model.to_string(),
        provider: provider.to_string(),
        requests,
        prompt,
        completion,
        cached,
        cost,
        last_label: last_label.to_string(),
    })
    .collect()
}

#[derive(Clone)]
struct EndpointStat {
    endpoint: String,
    raw_model: String,
    provider: String,
    requests: i64,
    prompt: i64,
    completion: i64,
    cached: i64,
    cost: f64,
    last_label: String,
}
fn preview_by_endpoint() -> Vec<EndpointStat> {
    [
        ("/v1/chat/completions", "claude-sonnet-4-5", "claude", 612, 1820000, 441000, 640000, 12.3, "12m ago"),
        ("/v1/responses", "gpt-5-codex", "codex", 489, 1260000, 358000, 420000, 9.1, "1h ago"),
        ("/v1/messages", "gemini-2.5-pro", "gemini", 356, 940000, 287000, 180000, 4.2, "3h ago"),
    ]
    .into_iter()
    .map(|(endpoint, raw_model, provider, requests, prompt, completion, cached, cost, last_label)| EndpointStat {
        endpoint: endpoint.to_string(),
        raw_model: raw_model.to_string(),
        provider: provider.to_string(),
        requests,
        prompt,
        completion,
        cached,
        cost,
        last_label: last_label.to_string(),
    })
    .collect()
}

const PREVIEW_LOGS: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    (
        "2026-12-14 10:24:31",
        "claude-sonnet-4-5",
        "claude",
        "claude-preview@example.com",
        "18432",
        "2048",
        "OK",
    ),
    (
        "2026-12-14 10:21:07",
        "gpt-5-codex",
        "codex",
        "Codex Preview",
        "9120",
        "1344",
        "OK",
    ),
    (
        "2026-12-14 10:18:44",
        "gemini-2.5-pro",
        "gemini",
        "Gemini Preview",
        "5120",
        "0",
        "FAILED",
    ),
    (
        "2026-12-14 10:15:02",
        "claude-sonnet-4-5",
        "claude",
        "claude-preview@example.com",
        "24576",
        "3102",
        "OK",
    ),
];

fn costs_split(prompt: i64, cached: i64, completion: i64, cost: f64) -> (f64, f64, f64) {
    let total = (prompt + completion) as f64;
    if total <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let rate = cost / total;
    let non_cached = (prompt - cached).max(0) as f64;
    (
        non_cached * rate,
        cached as f64 * rate,
        completion as f64 * rate,
    )
}

fn fmt_k(n: i64) -> String {
    fmt_compact(n)
}

fn fmt_chart_f(v: f64) -> String {
    fmt_compact(v.round() as i64)
}

fn fmt_cost4(v: f64) -> String {
    format!("${v:.4}")
}

fn stat_i64(v: &serde_json::Value, field: &str) -> i64 {
    v.get(field).and_then(serde_json::Value::as_f64).unwrap_or(0.0) as i64
}

fn stat_f64(v: &serde_json::Value, field: &str) -> f64 {
    v.get(field).and_then(serde_json::Value::as_f64).unwrap_or(0.0)
}

fn stat_text(v: &serde_json::Value, field: &str) -> String {
    v.get(field).and_then(serde_json::Value::as_str).unwrap_or("").to_string()
}

fn stats_group_rows(v: &serde_json::Value, group: &str) -> Option<Vec<(String, serde_json::Value)>> {
    let obj = v.get(group)?.as_object()?;
    Some(obj.iter().map(|(k, value)| (k.clone(), value.clone())).collect())
}

fn by_provider_from_api(v: &serde_json::Value) -> Option<Vec<ProviderStat>> {
    stats_group_rows(v, "byProvider").map(|rows| {
        rows.into_iter()
            .map(|(id, row)| ProviderStat {
                id,
                prompt: stat_i64(&row, "promptTokens"),
                completion: stat_i64(&row, "completionTokens"),
                requests: stat_i64(&row, "requests"),
                cost: stat_f64(&row, "cost"),
            })
            .collect()
    })
}

fn by_model_from_api(v: &serde_json::Value) -> Option<Vec<ModelStat>> {
    stats_group_rows(v, "byModel").map(|rows| {
        rows.into_iter()
            .map(|(_key, row)| ModelStat {
                raw_model: stat_text(&row, "rawModel"),
                provider: stat_text(&row, "provider"),
                requests: stat_i64(&row, "requests"),
                prompt: stat_i64(&row, "promptTokens"),
                completion: stat_i64(&row, "completionTokens"),
                cached: stat_i64(&row, "cachedTokens"),
                cost: stat_f64(&row, "cost"),
                last_label: stat_text(&row, "lastUsed"),
            })
            .collect()
    })
}

fn by_account_from_api(v: &serde_json::Value) -> Option<Vec<AccountStat>> {
    stats_group_rows(v, "byAccount").map(|rows| {
        rows.into_iter()
            .map(|(_key, row)| AccountStat {
                account_name: stat_text(&row, "accountName"),
                raw_model: stat_text(&row, "rawModel"),
                provider: stat_text(&row, "provider"),
                requests: stat_i64(&row, "requests"),
                prompt: stat_i64(&row, "promptTokens"),
                completion: stat_i64(&row, "completionTokens"),
                cached: stat_i64(&row, "cachedTokens"),
                cost: stat_f64(&row, "cost"),
                last_label: stat_text(&row, "lastUsed"),
            })
            .collect()
    })
}

fn by_apikey_from_api(v: &serde_json::Value) -> Option<Vec<ApiKeyStat>> {
    stats_group_rows(v, "byApiKey").map(|rows| {
        rows.into_iter()
            .map(|(_key, row)| ApiKeyStat {
                key_name: stat_text(&row, "keyName"),
                masked: stat_text(&row, "apiKeyMasked"),
                raw_model: stat_text(&row, "rawModel"),
                provider: stat_text(&row, "provider"),
                requests: stat_i64(&row, "requests"),
                prompt: stat_i64(&row, "promptTokens"),
                completion: stat_i64(&row, "completionTokens"),
                cached: stat_i64(&row, "cachedTokens"),
                cost: stat_f64(&row, "cost"),
                last_label: stat_text(&row, "lastUsed"),
            })
            .collect()
    })
}

fn by_endpoint_from_api(v: &serde_json::Value) -> Option<Vec<EndpointStat>> {
    stats_group_rows(v, "byEndpoint").map(|rows| {
        rows.into_iter()
            .map(|(_key, row)| EndpointStat {
                endpoint: stat_text(&row, "endpoint"),
                raw_model: stat_text(&row, "rawModel"),
                provider: stat_text(&row, "provider"),
                requests: stat_i64(&row, "requests"),
                prompt: stat_i64(&row, "promptTokens"),
                completion: stat_i64(&row, "completionTokens"),
                cached: stat_i64(&row, "cachedTokens"),
                cost: stat_f64(&row, "cost"),
                last_label: stat_text(&row, "lastUsed"),
            })
            .collect()
    })
}

fn recent_from_api(v: &serde_json::Value) -> Option<Vec<RecentReq>> {
    let items = v.get("recentRequests")?.as_array()?;
    Some(
        items
            .iter()
            .map(|row| RecentReq {
                model: stat_text(row, "model"),
                prompt: stat_i64(row, "promptTokens"),
                completion: stat_i64(row, "completionTokens"),
                status: stat_text(row, "status"),
                when: stat_text(row, "timestamp"),
            })
            .collect(),
    )
}

fn chart_from_api(v: &serde_json::Value) -> Option<Vec<ChartPoint>> {
    let items = v.as_array()?;
    Some(
        items
            .iter()
            .map(|row| ChartPoint {
                label: stat_text(row, "label"),
                tokens: stat_i64(row, "tokens"),
                requests: stat_i64(row, "requests"),
                cost: stat_f64(row, "cost"),
            })
            .collect(),
    )
}

// --- OverviewCards (usage/components/OverviewCards.vue) ---
#[component]
fn OverviewCards(
    #[prop(into)] totals: Signal<(i64, i64, i64, i64, f64)>,
) -> impl IntoView {
    // ponytail: totals dari /api/usage/stats nyata; sebelum fetch selesai tampil 0.
    let cards = move || {
        let (req, inp, cached, out, cost) = totals.get();
        vec![
            ("Total Requests", fmt_int(req), "text-text-main"),
            ("Total Input Tokens", fmt_int(inp), "text-primary"),
            ("Cached Tokens", fmt_int(cached), "text-info"),
            ("Output Tokens", fmt_int(out), "text-success"),
            ("Est. Cost", format!("~{}", fmt_cost(cost)), "text-warning"),
        ]
    };
    view! {
        <div class="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-5 sm:gap-4">
            {move || cards().into_iter().map(move |(label, value, cls)| view! {
                <Card pad=Pad::None class="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
                    <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">{label}</span>
                    <span class=format!("w-full truncate text-lg font-bold tabular-nums xl:text-xl {cls}") title=value.clone()>{value.clone()}</span>
                    {(label == "Est. Cost").then(|| view! { <span class="text-[10px] text-text-muted">"Estimated, not actual billing"</span> })}
                </Card>
            }).collect_view()}
        </div>
    }
}

// --- ProviderTopology (SVG statis; ReactFlow tidak diport) ---
#[component]
fn ProviderTopology() -> impl IntoView {
    const PROVIDERS: &[(&str, &str, &str, &str)] = &[
        ("claude", "Claude", "#D97757", "CL"),
        ("codex", "Codex", "#10A37F", "CO"),
        ("gemini", "Gemini", "#4285F4", "GE"),
        ("kiro", "Kiro", "#FF9900", "KI"),
        ("qoder", "Qoder", "#EC4899", "QO"),
        ("opencode", "OpenCode", "#6b7280", "OC"),
    ];
    // ponytail: Pan/zoom ReactFlow asal tidak diport; SVG statis setara.
    let (w, h, cx, cy) = (720.0f64, 432.0f64, 360.0f64, 216.0f64);
    let count = PROVIDERS.len() as f64;
    let min_rx = ((180.0 + 24.0) * count) / (2.0 * std::f64::consts::PI);
    let rx = 260.0f64.max(320.0f64.min(min_rx));
    let ry = 150.0f64.max(190.0f64.min(rx * 0.55));
    let nodes: Vec<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        bool,
        String,
        f64,
        f64,
    )> = PROVIDERS
        .iter()
        .enumerate()
        .map(|(i, (pid, name, color, icon))| {
            let active = *pid == "claude" || *pid == "codex";
            // ponytail: lastProvider preview = recentRequests[0] (claude, sudah active); isLast hanya bila tidak active.
            let is_last = !active && *pid == "claude";
            let angle =
                -std::f64::consts::FRAC_PI_2 + (2.0 * std::f64::consts::PI * i as f64) / count;
            let nx = cx + rx * angle.cos();
            let ny = cy + ry * angle.sin();
            let path = format!(
                "M {cx} {cy} C {} {cy} {} {}, {nx} {ny}",
                cx + (nx - cx) * 0.35,
                cx + (nx - cx) * 0.35,
                ny
            );
            (*pid, *name, *color, *icon, active, path, nx, ny)
        })
        .collect();
    let _ = w;
    view! {
        <div class="w-full min-w-0">
            <div class="h-[320px] w-full min-w-0 overflow-hidden rounded-[14px] lg-surface lg-pane-flow sm:h-[480px]">
                <svg viewBox="0 0 720 432" class="block h-full w-full" preserveAspectRatio="xMidYMid meet" role="img" aria-label="Provider topology">
                    <defs>
                        {nodes.iter().filter(|n| n.4).map(|n| view! {
                            <linearGradient id=format!("topology-gradient-provider-{}", n.0) gradientUnits="userSpaceOnUse" x1=cx y1=cy x2=n.6 y2=n.7>
                                <stop offset="0%" stop-color="var(--color-primary)" />
                                <stop offset="55%" stop-color="#fbbf24" />
                                <stop offset="100%" stop-color="#22d3ee" />
                            </linearGradient>
                        }).collect_view()}
                    </defs>
                    {nodes.iter().map(|n| {
                        let (stroke, sw, op) = if n.4 {
                            (format!("url(#topology-gradient-provider-{})", n.0), "11".to_string(), "0.38")
                        } else {
                            ("var(--color-border)".to_string(), "1".to_string(), "0.6")
                        };
                        view! {
                            <path d=n.5.clone() fill="none" stroke=stroke stroke-width=sw stroke-opacity=op stroke-linecap="round" />
                            {n.4.then(|| view! {
                                <path d=n.5.clone() fill="none" stroke=format!("url(#topology-gradient-provider-{})", n.0) stroke-width="5" stroke-opacity="0.9" stroke-linecap="round" />
                            })}
                        }
                    }).collect_view()}
                    <foreignObject x="295" y="194" width="130" height="44">
                        <div class="flex h-full items-center justify-center rounded-[16px] border px-2 topology-router-core border-primary bg-gradient-to-br from-primary/25 via-amber-400/20 to-cyan-400/25">
                            <img src="/favicon.svg" alt="9Router" class="mr-2 h-6 w-6 topology-router-icon" loading="lazy" decoding="async" />
                            <span class="text-sm font-bold topology-router-label text-primary">"9Router"</span>
                            <span class="topology-router-badge ml-2 rounded-full bg-brand-600 px-1.5 py-0.5 text-xs font-bold tabular-nums text-white">"2"</span>
                        </div>
                    </foreignObject>
                    {nodes.iter().map(|n| view! {
                        <foreignObject x=(n.6 - 75.0) y=(n.7 - 22.0) width="150" height="44">
                            <div class="flex h-full items-center gap-2.5 rounded-[14px] border bg-surface px-3 transition-[border-color,box-shadow] duration-300"
                                style=if n.4 { format!("border-color:{};box-shadow:0 0 0 3px {}18, 0 0 22px {}38", n.2, n.2, n.2) } else { "border-color:var(--color-border);box-shadow:none".to_string() }>
                                <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-md" style=format!("background-color:{}15", n.2)>
                                    <ProviderIconImg src=format!("/providers/{}.png", n.0) alt=n.1.to_string() size=24 class="h-6 w-6 rounded-sm object-contain" fallback_text=n.3.to_string() fallback_color=n.2.to_string() />
                                </div>
                                <span class="truncate text-sm font-medium" style=format!("color:{}", if n.4 { n.2 } else { "var(--color-text-main)" })>{n.1}</span>
                                <span class="sr-only">{if n.4 { "Active" } else { "Idle" }}</span>
                                {n.4.then(|| view! {
                                    <span class="relative flex h-2 w-2 shrink-0">
                                        <span class="absolute inline-flex h-full w-full animate-ping rounded-full opacity-60" style=format!("background-color:{}", n.2) />
                                        <span class="relative inline-flex h-2 w-2 rounded-full" style=format!("background-color:{}", n.2) />
                                    </span>
                                })}
                            </div>
                        </foreignObject>
                    }).collect_view()}
                </svg>
            </div>
            <div class="mt-2 flex flex-wrap items-center gap-3 px-1 text-[11px] text-text-muted">
                <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-gradient-to-r from-primary to-cyan-400" />"Active"</span>
                <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-amber-500" />"Last"</span>
                <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-red-500" />"Error"</span>
                <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-border" />"Idle"</span>
            </div>
        </div>
    }
}
#[derive(Clone)]
struct RecentReq {
    model: String,
    prompt: i64,
    completion: i64,
    status: String,
    when: String,
}
fn preview_recent() -> Vec<RecentReq> {
    [
        ("claude-sonnet-4-5", 18432, 2048, "success", "6m ago"),
        ("gpt-5-codex", 9120, 1344, "success", "24m ago"),
        ("gemini-2.5-pro", 5120, 0, "error", "1h ago"),
        ("deepseek-v4-flash", 6340, 812, "success", "2h ago"),
    ]
    .into_iter()
    .map(|(model, prompt, completion, status, when)| RecentReq {
        model: model.to_string(),
        prompt,
        completion,
        status: status.to_string(),
        when: when.to_string(),
    })
    .collect()
}

#[component]
fn RecentRequests(#[prop(into)] recent: Signal<Vec<RecentReq>>) -> impl IntoView {
    view! {
        <Card pad=Pad::Sm class="flex min-w-0 flex-col overflow-hidden">
            <div style="height:480px" class="flex min-w-0 flex-col">
                <div class="border-b border-border px-1 py-2 shrink-0">
                    <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">"Recent Requests"</span>
                </div>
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
                            {move || recent.get().into_iter().map(|r| {
                                view! {
                                <tr class="transition-colors hover:bg-surface-2">
                                    <td class="py-1.5"><span class=format!("block h-1.5 w-1.5 rounded-full {}", if r.status == "success" { "bg-success" } else { "bg-error" }) /></td>
                                    <td class="max-w-[120px] truncate py-1.5 font-mono" title=r.model.clone()>{r.model.clone()}</td>
                                    <td class="whitespace-nowrap py-1.5 text-right">
                                        <span class="text-primary">{format!("{}↑", fmt_int(r.prompt))}</span>" "
                                        <span class="text-success">{format!("{}↓", fmt_int(r.completion))}</span>
                                    </td>
                                    // ponytail: TimeAgo asal interval tiap detik; di sini teks statis dari preview (tanpa timer).
                                    <td class="whitespace-nowrap py-1.5 text-right text-text-muted">{r.when.clone()}</td>
                                </tr>
                            }}).collect_view()}
                        </tbody>
                    </table>
                </div>
            </div>
        </Card>
    }
}

// --- UsageChart (SVG area) ---
#[derive(Clone)]
struct ChartPoint {
    label: String,
    tokens: i64,
    requests: i64,
    cost: f64,
}
fn preview_chart() -> Vec<ChartPoint> {
    [
        ("00:00", 184000, 96, 0.42),
        ("02:00", 132000, 71, 0.31),
        ("04:00", 98000, 54, 0.23),
        ("06:00", 156000, 83, 0.36),
        ("08:00", 342000, 178, 0.79),
        ("10:00", 518000, 264, 1.18),
        ("12:00", 476000, 241, 1.09),
        ("14:00", 559000, 289, 1.27),
        ("16:00", 623000, 317, 1.41),
        ("18:00", 498000, 255, 1.13),
        ("20:00", 387000, 197, 0.88),
        ("22:00", 264000, 139, 0.61),
    ]
    .into_iter()
    .map(|(label, tokens, requests, cost)| ChartPoint {
        label: label.to_string(),
        tokens,
        requests,
        cost,
    })
    .collect()
}

#[component]
fn UsageChart(#[prop(into)] chart: Signal<Vec<ChartPoint>>) -> impl IntoView {
    let (view_mode, set_view_mode) = signal("tokens".to_string());
    // ponytail: hover SVG asal memakai ref indeks; diganti signal lokal (title attr tetap memberi info tanpa hover).
    let (hover, set_hover) = signal(-1i64);
    let cfg = Signal::derive(move || match view_mode.get().as_str() {
        "requests" => ("requests", "#14b8a6", "gradRequests"),
        "cost" => ("cost", "#f59e0b", "gradCost"),
        _ => ("tokens", "#6366f1", "gradTokens"),
    });
    let val_of = |p: &ChartPoint, key: &str| -> f64 {
        match key {
            "requests" => p.requests as f64,
            "cost" => p.cost,
            _ => p.tokens as f64,
        }
    };
    let (w, h, pl, pr, pt, pb) = (720.0f64, 220.0f64, 52.0f64, 8.0f64, 8.0f64, 24.0f64);
    let max_v = Signal::derive(move || {
        let key = cfg.get().0;
        chart
            .get()
            .iter()
            .map(|p| val_of(p, key))
            .fold(1.0f64, f64::max)
    });
    let x_at = move |i: usize, n: usize| -> f64 {
        if n <= 1 {
            pl
        } else {
            pl + (i as f64 * (w - pl - pr)) / ((n - 1) as f64)
        }
    };
    let y_at = move |v: f64| -> f64 { pt + (1.0 - v / max_v.get()) * (h - pt - pb) };
    let line_path = Signal::derive(move || {
        let key = cfg.get().0;
        let points = chart.get();
        let n = points.len();
        let pts: Vec<String> = points
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{:.1},{:.1}", x_at(i, n), y_at(val_of(p, key))))
            .collect();
        if pts.is_empty() {
            String::new()
        } else {
            format!("M{}", pts.join(" L"))
        }
    });
    let area_path = Signal::derive(move || {
        let lp = line_path.get();
        if lp.is_empty() {
            String::new()
        } else {
            let n = chart.get().len();
            format!(
                "{lp} L{:.1},{} L{pl},{} Z",
                x_at(n.saturating_sub(1), n),
                h - pb,
                h - pb
            )
        }
    });
    let fmt_v = move |v: f64| -> String {
        match cfg.get().0 {
            "requests" => format!("{}", v.round() as i64),
            "cost" => fmt_cost4(v),
            _ => fmt_chart_f(v),
        }
    };
    let label_of = move || match cfg.get().0 {
        "requests" => "Requests",
        "cost" => "Cost",
        _ => "Tokens",
    };
    view! {
        <Card pad=Pad::Sm class="flex min-w-0 flex-col gap-3">
            <div class="grid w-full items-center gap-1 rounded-full lg-inset p-1 sm:w-auto sm:self-start" style="grid-template-columns:repeat(3,minmax(0,1fr))">
                {[("tokens", "Tokens"), ("requests", "Requests"), ("cost", "Cost")].into_iter().map(|(v, l)| view! {
                    <button type="button"
                        aria-pressed=move || view_mode.get() == v
                        class=move || format!("px-3 py-1 rounded-full text-sm font-medium transition-colors {}", if view_mode.get() == v { "bg-[#e56a4a] text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                        on:click=move |_| set_view_mode.set(v.to_string())>{l}</button>
                }).collect_view()}
            </div>
            <div class="relative">
                <svg viewBox="0 0 720 220" class="block h-[220px] w-full text-text-muted" role="img" aria-label=move || format!("{} chart", label_of()) on:mouseleave=move |_| set_hover.set(-1)>
                    <defs>
                        <linearGradient id=move || format!("usage-{}", cfg.get().2) x1="0" y1="0" x2="0" y2="1">
                            <stop offset="5%" stop-color=move || cfg.get().1 stop-opacity="0.25" />
                            <stop offset="95%" stop-color=move || cfg.get().1 stop-opacity="0" />
                        </linearGradient>
                    </defs>
                    {[0.0, 0.25, 0.5, 0.75, 1.0].into_iter().map(|f| {
                        let y = pt + (1.0 - f) * (h - pt - pb);
                        view! {
                            <g>
                                <line x1=pl x2=(w - pr) y1=y y2=y stroke="var(--color-border)" stroke-dasharray="3 3" stroke-opacity="0.6" />
                                <text x=(pl - 8.0) y=(y + 3.0) text-anchor="end" font-size="10" fill="currentColor" fill-opacity="0.5">{move || fmt_v(max_v.get() * f)}</text>
                            </g>
                        }
                    }).collect_view()}
                    <path d=move || area_path.get() fill=move || format!("url(#usage-{})", cfg.get().2) stroke="none" />
                    <path d=move || line_path.get() fill="none" stroke=move || cfg.get().1 stroke-width="2" />
                    {move || {
                        let points = chart.get();
                        let n = points.len();
                        points.into_iter().enumerate().map(|(i, p)| view! {
                        <g>
                            <rect x=(x_at(i, n) - 10.0) y=pt width="20" height=(h - pt - pb) fill="transparent" on:mouseenter=move |_| set_hover.set(i as i64)>
                                <title>{format!("{}: {} {}", p.label, fmt_v(val_of(&p, cfg.get().0)), label_of())}</title>
                            </rect>
                        </g>
                        }).collect_view()
                    }}
                    {move || {
                        let points = chart.get();
                        let n = points.len();
                        points.into_iter().enumerate().filter(|(i, _)| i % 2 == 0 || *i == n.saturating_sub(1)).map(|(i, p)| view! {
                        <text x=x_at(i, n) y=(h - 6.0) text-anchor="middle" font-size="10" fill="currentColor" fill-opacity="0.5">{p.label.clone()}</text>
                        }).collect_view()
                    }}
                </svg>
                <Show when=move || { hover.get() >= 0 }>
                    <div class="pointer-events-none absolute top-1 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg"
                        style=move || format!("left:{}%;background-color:var(--color-surface);border-color:var(--color-border);color:var(--color-text-main)", (x_at(hover.get().max(0) as usize, chart.get().len()) / w * 100.0 - 6.0).clamp(2.0, 88.0))>
                        <span class="font-medium">{move || chart.get().get(hover.get() as usize).map(|p| p.label.clone()).unwrap_or_default()}</span>
                        <span class="text-text-muted">{move || format!(" · {}: ", label_of())}</span>
                        <span class="tabular-nums font-semibold">{move || chart.get().get(hover.get() as usize).map(|p| fmt_v(val_of(p, cfg.get().0))).unwrap_or_default()}</span>
                    </div>
                </Show>
            </div>
        </Card>
    }
}

// --- ProviderBarChart ---
#[component]
fn ProviderBarChart(#[prop(into)] providers: Signal<Vec<ProviderStat>>) -> impl IntoView {
    let (view_mode, set_view_mode) = signal("tokens".to_string());
    let (hover, set_hover) = signal(-1i64);
    let idx_of = |id: &str| -> f64 {
        providers
            .get_untracked()
            .iter()
            .position(|p| p.id == id)
            .map(|i| i as f64)
            .unwrap_or(0.0)
    };
    let _ = idx_of;
    let data = Signal::derive(move || {
        let mode_tokens = view_mode.get() == "tokens";
        let mut rows: Vec<(String, i64)> = providers
            .get()
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    if mode_tokens {
                        p.prompt + p.completion
                    } else {
                        p.requests
                    },
                )
            })
            .filter(|(_, v)| *v > 0)
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        rows
    });
    let max_v = Signal::derive(move || data.get().iter().map(|d| d.1).max().unwrap_or(1).max(1));
    let (w, h, pl, pr, pt, pb) = (720.0f64, 180.0f64, 52.0f64, 8.0f64, 8.0f64, 26.0f64);
    const COLORS: &[&str] = &[
        "#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6", "#06b6d4", "#10b981", "#f97316",
    ];
    let slot = move |n: usize| (w - pl - pr) / (n.max(1) as f64);
    let bar_w = move |n: usize| 48.0f64.min(slot(n) * 0.62);
    let bar_x = move |i: usize, n: usize| pl + i as f64 * slot(n) + (slot(n) - bar_w(n)) / 2.0;
    let bar_h = move |v: i64| (v as f64 / max_v.get().max(1) as f64) * (h - pt - pb);
    let lbl = move || {
        if view_mode.get() == "tokens" {
            "Tokens"
        } else {
            "Requests"
        }
    };
    let fmtv = move |v: i64| {
        if view_mode.get() == "tokens" {
            fmt_chart_f(v as f64)
        } else {
            v.to_string()
        }
    };
    view! {
        <Card pad=Pad::Sm class="flex min-w-0 flex-col gap-3">
            <div class="flex items-center justify-between gap-2">
                <span class="text-sm font-semibold text-text-muted uppercase tracking-wide">"By Provider"</span>
                <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1">
                    {[("tokens", "Tokens"), ("requests", "Requests")].into_iter().map(|(v, l)| view! {
                        <button type="button" aria-pressed=move || view_mode.get() == v
                            class=move || format!("px-2.5 py-0.5 rounded-full text-xs font-medium transition-colors {}", if view_mode.get() == v { "bg-[#e56a4a] text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                            on:click=move |_| set_view_mode.set(v.to_string())>{l}</button>
                    }).collect_view()}
                </div>
            </div>
            <Show when=move || !data.get().is_empty() fallback=|| view! { <div class="h-44 flex items-center justify-center text-text-muted text-sm">"No provider usage yet"</div> }>
                <div class="relative">
                    <svg viewBox="0 0 720 180" class="block h-[180px] w-full text-text-muted" role="img" aria-label="Usage by provider chart" on:mouseleave=move |_| set_hover.set(-1)>
                        {[0.0, 0.5, 1.0].into_iter().map(|f| {
                            let y = pt + (1.0 - f) * (h - pt - pb);
                            view! {
                                <g>
                                    <line x1=pl x2=(w - pr) y1=y y2=y stroke="var(--color-border)" stroke-dasharray="3 3" stroke-opacity="0.6" />
                                    <text x=(pl - 8.0) y=(y + 3.0) text-anchor="end" font-size="10" fill="currentColor" fill-opacity="0.5">{move || fmtv((max_v.get() as f64 * f).round() as i64)}</text>
                                </g>
                            }
                        }).collect_view()}
                        {move || data.get().into_iter().enumerate().map(|(i, (name, val))| {
                            let n = data.get().len();
                            let trunc = if name.len() > 10 { format!("{}…", &name[..10]) } else { name.to_string() };
                            view! {
                                <g>
                                    <rect x=bar_x(i, n) y=(h - pb - bar_h(val)) width=bar_w(n) height=bar_h(val) rx="4" fill=COLORS[i % COLORS.len()] fill-opacity="0.85" on:mouseenter=move |_| set_hover.set(i as i64)>
                                        <title>{format!("{}: {} {}", name, fmtv(val), lbl())}</title>
                                    </rect>
                                    <text x=(bar_x(i, n) + bar_w(n) / 2.0) y=(h - pb + 14.0) text-anchor="middle" font-size="10" fill="currentColor" fill-opacity="0.6">{trunc}</text>
                                </g>
                            }
                        }).collect_view()}
                    </svg>
                    <Show when=move || { hover.get() >= 0 }>
                        <div class="pointer-events-none absolute top-1 right-2 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg" style="background-color:var(--color-surface);border-color:var(--color-border);color:var(--color-text-main)">
                            <span class="font-medium">{move || data.get().get(hover.get() as usize).map(|d| d.0.clone()).unwrap_or_default()}</span>
                            <span class="text-text-muted">{move || format!(" · {}: ", lbl())}</span>
                            <span class="tabular-nums font-semibold">{move || data.get().get(hover.get() as usize).map(|d| fmtv(d.1)).unwrap_or_default()}</span>
                        </div>
                    </Show>
                </div>
            </Show>
        </Card>
    }
}

// --- TopModelsChart ---
#[component]
fn TopModelsChart(#[prop(into)] models: Signal<Vec<ModelStat>>) -> impl IntoView {
    let (view_mode, set_view_mode) = signal("tokens".to_string());
    let (hover, set_hover) = signal(-1i64);
    const COLORS: &[&str] = &["#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6"];
    let trunc = |s: &str| -> String {
        if s.chars().count() > 16 {
            let t: String = s.chars().take(16).collect();
            format!("{t}…")
        } else {
            s.to_string()
        }
    };
    let data = Signal::derive(move || {
        let mode_tokens = view_mode.get() == "tokens";
        let mut rows: Vec<(String, i64)> = models
            .get()
            .iter()
            .map(|m| {
                (
                    trunc(&m.raw_model),
                    if mode_tokens {
                        m.prompt + m.completion
                    } else {
                        m.requests
                    },
                )
            })
            .filter(|(_, v)| *v > 0)
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        rows.truncate(5);
        rows
    });
    let max_v = Signal::derive(move || data.get().iter().map(|d| d.1).max().unwrap_or(1).max(1));
    let lbl = move || {
        if view_mode.get() == "tokens" {
            "Tokens"
        } else {
            "Requests"
        }
    };
    let fmtv = move |v: i64| {
        if view_mode.get() == "tokens" {
            fmt_chart_f(v as f64)
        } else {
            v.to_string()
        }
    };
    view! {
        <Card pad=Pad::Sm class="flex min-w-0 flex-col gap-3">
            <div class="flex items-center justify-between gap-2">
                <span class="text-sm font-semibold text-text-muted uppercase tracking-wide">"Top Models"</span>
                <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1">
                    {[("tokens", "Tokens"), ("requests", "Requests")].into_iter().map(|(v, l)| view! {
                        <button type="button" aria-pressed=move || view_mode.get() == v
                            class=move || format!("px-2.5 py-0.5 rounded-full text-xs font-medium transition-colors {}", if view_mode.get() == v { "bg-[#e56a4a] text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                            on:click=move |_| set_view_mode.set(v.to_string())>{l}</button>
                    }).collect_view()}
                </div>
            </div>
            <Show when=move || !data.get().is_empty() fallback=|| view! { <div class="h-44 flex items-center justify-center text-text-muted text-sm">"No model usage yet"</div> }>
                <div class="relative flex flex-col gap-2 py-1" on:mouseleave=move |_| set_hover.set(-1)>
                    {move || data.get().into_iter().enumerate().map(|(i, (name, val))| {
                        let pct = (val as f64 / max_v.get().max(1) as f64 * 100.0).max(4.0);
                        view! {
                            <div class="flex items-center gap-2" on:mouseenter=move |_| set_hover.set(i as i64)>
                                <span class="w-[110px] shrink-0 truncate text-[10px] text-text-muted" title=name.clone()>{name.clone()}</span>
                                <div class="h-7 min-w-0 flex-1">
                                    <div class="flex h-full items-center rounded-r-[4px] px-1.5 text-[10px] font-medium tabular-nums text-white"
                                        style=format!("width:{pct}%;background-color:{};opacity:0.85", COLORS[i % COLORS.len()])
                                        title=format!("{}: {} {}", name, fmtv(val), lbl())>{fmtv(val)}</div>
                                </div>
                            </div>
                        }
                    }).collect_view()}
                    <Show when=move || { hover.get() >= 0 }>
                        <div class="pointer-events-none absolute top-0 right-2 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg" style="background-color:var(--color-surface);border-color:var(--color-border);color:var(--color-text-main)">
                            <span class="font-medium">{move || data.get().get(hover.get() as usize).map(|d| d.0.clone()).unwrap_or_default()}</span>
                            <span class="text-text-muted">{move || format!(" · {}: ", lbl())}</span>
                            <span class="tabular-nums font-semibold">{move || data.get().get(hover.get() as usize).map(|d| fmtv(d.1)).unwrap_or_default()}</span>
                        </div>
                    </Show>
                </div>
            </Show>
        </Card>
    }
}

// --- UsageTable (group summary/detail, value cols: costs/tokens) ---
#[derive(Clone)]
struct RowItem {
    first_cells: Vec<String>,
    provider: String,
    pending: i64,
    requests: i64,
    last_label: String,
    prompt: i64,
    cached: i64,
    completion: i64,
    total_tokens: i64,
    cost: f64,
    input_cost: f64,
    cached_cost: f64,
    output_cost: f64,
}

#[derive(Clone)]
struct Group {
    key: String,
    summary_requests: i64,
    summary_last: String,
    summary_prompt: i64,
    summary_cached: i64,
    summary_completion: i64,
    summary_total: i64,
    summary_cost: f64,
    summary_input: f64,
    summary_cachedc: f64,
    summary_output: f64,
    items: Vec<RowItem>,
}

fn make_row(
    first: Vec<String>,
    provider: &str,
    requests: i64,
    prompt: i64,
    cached: i64,
    completion: i64,
    cost: f64,
    last: &str,
) -> RowItem {
    let (ic, cc, oc) = costs_split(prompt, cached, completion, cost);
    RowItem {
        first_cells: first,
        provider: provider.to_string(),
        pending: 0,
        requests,
        last_label: last.to_string(),
        prompt,
        cached,
        completion,
        total_tokens: prompt + completion,
        cost,
        input_cost: ic,
        cached_cost: cc,
        output_cost: oc,
    }
}

fn group_rows(rows: Vec<RowItem>, key_of: &dyn Fn(&RowItem) -> String) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for r in rows {
        let k = key_of(&r);
        let idx = groups.iter().position(|g| g.key == k);
        let g = match idx {
            Some(i) => &mut groups[i],
            None => {
                groups.push(Group {
                    key: k.clone(),
                    summary_requests: 0,
                    summary_last: String::new(),
                    summary_prompt: 0,
                    summary_cached: 0,
                    summary_completion: 0,
                    summary_total: 0,
                    summary_cost: 0.0,
                    summary_input: 0.0,
                    summary_cachedc: 0.0,
                    summary_output: 0.0,
                    items: Vec::new(),
                });
                groups.last_mut().unwrap()
            }
        };
        g.summary_requests += r.requests;
        g.summary_prompt += r.prompt;
        g.summary_cached += r.cached;
        g.summary_completion += r.completion;
        g.summary_total += r.total_tokens;
        g.summary_cost += r.cost;
        g.summary_input += r.input_cost;
        g.summary_cachedc += r.cached_cost;
        g.summary_output += r.output_cost;
        if !r.last_label.is_empty() {
            g.summary_last = r.last_label.clone();
        }
        g.items.push(r);
    }
    groups
}

#[component]
fn UsageTableView(
    #[prop(into)] table_view: Signal<String>,
    #[prop(into)] view_mode: Signal<String>,
    #[prop(into)] sort_by: Signal<String>,
    #[prop(into)] sort_order: Signal<String>,
    #[prop(into)] by_model: Signal<Vec<ModelStat>>,
    #[prop(into)] by_account: Signal<Vec<AccountStat>>,
    #[prop(into)] by_apikey: Signal<Vec<ApiKeyStat>>,
    #[prop(into)] by_endpoint: Signal<Vec<EndpointStat>>,
    #[prop(optional)] on_sort: Option<Callback<String>>,
) -> impl IntoView {
    let (expanded, set_expanded) = signal(Vec::<String>::new());
    let columns = Signal::derive(move || -> Vec<(&'static str, &'static str, bool)> {
        match table_view.get().as_str() {
            "account" => vec![
                ("rawModel", "Model", false),
                ("provider", "Provider", false),
                ("accountName", "Account", false),
                ("requests", "Requests", true),
                ("lastUsed", "Last", true),
            ],
            "apiKey" => vec![
                ("keyName", "API Key Name", false),
                ("rawModel", "Model", false),
                ("provider", "Provider", false),
                ("requests", "Requests", true),
                ("lastUsed", "Last", true),
            ],
            "endpoint" => vec![
                ("endpoint", "Endpoint", false),
                ("rawModel", "Model", false),
                ("provider", "Provider", false),
                ("requests", "Requests", true),
                ("lastUsed", "Last", true),
            ],
            _ => vec![
                ("rawModel", "Model", false),
                ("provider", "Provider", false),
                ("requests", "Requests", true),
                ("lastUsed", "Last", true),
            ],
        }
    });
    let empty_msg = move || match table_view.get().as_str() {
        "account" => "No account-specific usage recorded yet.",
        "apiKey" => "No API key usage recorded yet.",
        "endpoint" => "No endpoint usage recorded yet.",
        _ => "No usage recorded yet.",
    };
    let value_cols = Signal::derive(move || -> [(&'static str, &'static str); 4] {
        if view_mode.get() == "tokens" {
            [
                ("promptTokens", "Input"),
                ("cachedTokens", "Cached"),
                ("completionTokens", "Output"),
                ("totalTokens", "Total"),
            ]
        } else {
            [
                ("promptTokens", "Input"),
                ("cachedCost", "Cached"),
                ("completionTokens", "Output"),
                ("cost", "Total"),
            ]
        }
    });
    let grouped = Signal::derive(move || -> Vec<Group> {
        let view = table_view.get();
        let by = sort_by.get();
        let ord = sort_order.get();
        let field = |r: &RowItem, f: &str| -> String {
            match f {
                "rawModel" => r.first_cells.first().cloned().unwrap_or_default(),
                "requests" => r.requests.to_string(),
                "lastUsed" => r.last_label.clone(),
                _ => String::new(),
            }
        };
        let sort_rows = |mut rows: Vec<RowItem>| -> Vec<RowItem> {
            rows.sort_by(|a, b| {
                let va = field(a, &by);
                let vb = field(b, &by);
                let cmp = if by == "requests" {
                    a.requests.cmp(&b.requests)
                } else {
                    va.to_lowercase().cmp(&vb.to_lowercase())
                };
                if ord == "asc" {
                    cmp
                } else {
                    cmp.reverse()
                }
            });
            rows
        };
        match view.as_str() {
            "account" => {
                let rows: Vec<RowItem> = by_account
                    .get()
                    .iter()
                    .map(|a| {
                        make_row(
                            vec![a.account_name.clone(), a.raw_model.clone()],
                            &a.provider,
                            a.requests,
                            a.prompt,
                            a.cached,
                            a.completion,
                            a.cost,
                            &a.last_label,
                        )
                    })
                    .collect();
                group_rows(sort_rows(rows), &|r: &RowItem| {
                    r.first_cells.first().cloned().unwrap_or_default()
                })
            }
            "apiKey" => {
                let rows: Vec<RowItem> = by_apikey
                    .get()
                    .iter()
                    .map(|a| {
                        make_row(
                            vec![
                                format!("{} ({})", a.key_name, a.masked),
                                a.masked.clone(),
                                a.raw_model.clone(),
                            ],
                            &a.provider,
                            a.requests,
                            a.prompt,
                            a.cached,
                            a.completion,
                            a.cost,
                            &a.last_label,
                        )
                    })
                    .collect();
                group_rows(sort_rows(rows), &|r: &RowItem| {
                    r.first_cells.first().cloned().unwrap_or_default()
                })
            }
            "endpoint" => {
                let rows: Vec<RowItem> = by_endpoint
                    .get()
                    .iter()
                    .map(|a| {
                        make_row(
                            vec![a.endpoint.clone(), a.raw_model.clone()],
                            &a.provider,
                            a.requests,
                            a.prompt,
                            a.cached,
                            a.completion,
                            a.cost,
                            &a.last_label,
                        )
                    })
                    .collect();
                group_rows(sort_rows(rows), &|r: &RowItem| {
                    r.first_cells.first().cloned().unwrap_or_default()
                })
            }
            _ => {
                let rows: Vec<RowItem> = by_model
                    .get()
                    .iter()
                    .map(|m| {
                        make_row(
                            vec![m.raw_model.clone()],
                            &m.provider,
                            m.requests,
                            m.prompt,
                            m.cached,
                            m.completion,
                            m.cost,
                            &m.last_label,
                        )
                    })
                    .collect();
                group_rows(sort_rows(rows), &|r: &RowItem| {
                    r.first_cells.first().cloned().unwrap_or_default()
                })
            }
        }
    });
    let total_span = Signal::derive(move || columns.get().len() + value_cols.get().len());
    view! {
        <Card pad=Pad::None class="overflow-hidden">
            <div class="overflow-x-auto">
                <table class="w-full table-fixed text-left text-sm tabular-nums [&_td]:truncate [&_th]:overflow-hidden">
                    <thead class="bg-[var(--lg-pane-tint)] text-[11px] uppercase tracking-wide text-text-muted backdrop-blur-md">
                        <tr>
                            {move || columns.get().into_iter().map(|(field, label, right)| view! {
                                <th aria-sort=move || if sort_by.get() == field { if sort_order.get() == "asc" { "ascending" } else { "descending" } } else { "none" }
                                    class=format!("whitespace-nowrap border-b border-border-subtle px-3 py-2 font-medium {}", if right { "text-right" } else { "" })
                                >
                                    <button type="button"
                                        class=format!("inline-flex w-full items-center gap-1 whitespace-nowrap rounded-md px-1 py-0.5 transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.06] {}", if right { "justify-end" } else { "justify-start" })
                                        on:click=move |_| { if let Some(cb) = on_sort { cb.run(field.to_string()); } }
                                    >
                                        {label}
                                        {move || if sort_by.get() != field { view! { <span class="ml-0.5 shrink-0 text-[10px] opacity-25">"↕"</span> }.into_any() } else { view! { <span class="ml-0.5 shrink-0 text-[10px]">{move || if sort_order.get() == "asc" { "↑" } else { "↓" }}</span> }.into_any() }}
                                    </button>
                                </th>
                            }).collect_view()}
                            {move || value_cols.get().into_iter().map(|(field, label)| view! {
                                <th aria-sort=move || if sort_by.get() == field { if sort_order.get() == "asc" { "ascending" } else { "descending" } } else { "none" }
                                    class="whitespace-nowrap border-b border-border-subtle px-3 py-2 text-right font-medium"
                                >
                                    <button type="button" class="inline-flex w-full items-center justify-end gap-1 whitespace-nowrap rounded-md px-1 py-0.5 transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                                        on:click=move |_| { if let Some(cb) = on_sort { cb.run(field.to_string()); } }
                                    >
                                        {label}
                                        {move || if sort_by.get() != field { view! { <span class="ml-0.5 shrink-0 text-[10px] opacity-25">"↕"</span> }.into_any() } else { view! { <span class="ml-0.5 shrink-0 text-[10px]">{move || if sort_order.get() == "asc" { "↑" } else { "↓" }}</span> }.into_any() }}
                                    </button>
                                </th>
                            }).collect_view()}
                        </tr>
                    </thead>
                    <tbody class="divide-y divide-border-subtle">
                        {move || grouped.get().into_iter().map(|g| {
                            let gkey = g.key.clone();
                            let gkey2 = g.key.clone();
                            let gkey_open = g.key.clone();
                            let is_open = move || expanded.get().contains(&gkey_open);
                            let is_open2 = is_open.clone();
                            let is_open3 = is_open.clone();
                            let view = table_view.get();
                            let view_cells = view.clone();
                            let detail_cells = move |item: &RowItem| -> Vec<(&str, String)> {
                                match view_cells.as_str() {
                                    "account" => vec![("td", item.first_cells.first().cloned().unwrap_or_default()), ("td", item.first_cells.get(1).cloned().unwrap_or_default())],
                                    "apiKey" => vec![("td", item.first_cells.get(1).cloned().unwrap_or_default()), ("td", item.first_cells.get(2).cloned().unwrap_or_default())],
                                    "endpoint" => vec![("td", item.first_cells.first().cloned().unwrap_or_default()), ("td", item.first_cells.get(1).cloned().unwrap_or_default())],
                                    _ => vec![("td", item.first_cells.first().cloned().unwrap_or_default())],
                                }
                            };
                            // summary cells count per view (model:1, others:2) + leading group cell handled in row
                            let summary_dashes = if view == "model" { 1 } else { 2 };
                            view! {
                                <>
                                <tr class="group-summary cursor-pointer transition-colors hover:bg-white/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40 dark:hover:bg-white/[0.04]"
                                    tabindex="0"
                                    aria-expanded=move || is_open2()
                                    on:click=move |_| set_expanded.update(|v: &mut Vec<String>| { if v.contains(&gkey) { v.retain(|x| x != &gkey); } else { v.push(gkey.clone()); } })
                                >
                                    <td class="px-3 py-2.5">
                                        <div class="flex items-center gap-2">
                                            <span class=move || format!("flex h-6 w-6 shrink-0 items-center justify-center rounded-full lg-inset transition-transform {}", if is_open3() { "rotate-90" } else { "" } )>
                                                <span class="material-symbols-outlined text-[15px] leading-none text-text-muted">"chevron_right"</span>
                                            </span>
                                            <span title=gkey2.clone() class="min-w-0 truncate font-medium transition-colors">{gkey2.clone()}</span>
                                        </div>
                                    </td>
                                    {(0..summary_dashes).map(|_| view! { <td class="px-3 py-2.5 text-text-muted">"—"</td> }).collect_view()}
                                    <td class="px-3 py-2.5 text-right">{fmt_int(g.summary_requests)}</td>
                                    <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{g.summary_last.clone()}</td>
                                    {move || if view_mode.get() == "tokens" { view! {
                                        <>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{fmt_int(g.summary_prompt)}</td>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{if g.summary_cached > 0 { fmt_int(g.summary_cached) } else { "—".to_string() }}</td>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{fmt_int(g.summary_completion)}</td>
                                            <td class="px-3 py-2.5 text-right font-semibold">{fmt_int(g.summary_total)}</td>
                                        </>
                                    }.into_any() } else { view! {
                                        <>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{fmt_cost(g.summary_input)}</td>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{if g.summary_cachedc > 0.0 { fmt_cost(g.summary_cachedc) } else { "—".to_string() }}</td>
                                            <td class="px-3 py-2.5 text-right text-text-muted">{fmt_cost(g.summary_output)}</td>
                                            <td class="px-3 py-2.5 text-right"><span class="text-[13px] font-semibold text-warning">{fmt_cost(g.summary_cost)}</span></td>
                                        </>
                                    }.into_any() }}
                                </tr>
                                {move || if is_open() { let view = view.clone(); let items = g.items.clone(); items.into_iter().map(|item| {
                                    let provider_txt = item.provider.clone();
                                    let pending = item.pending;
                                    let requests = item.requests;
                                    let last_label = item.last_label.clone();
                                    let prompt = item.prompt;
                                    let cached = item.cached;
                                    let completion = item.completion;
                                    let total_tokens = item.total_tokens;
                                    let input_cost = item.input_cost;
                                    let cached_cost = item.cached_cost;
                                    let output_cost = item.output_cost;
                                    let cost = item.cost;
                                    let cells = detail_cells(&item);
                                    view! {
                                        <tr class="group-detail transition-colors hover:bg-white/25 dark:hover:bg-white/[0.03] [&>td:first-child]:pl-11">
                                            {cells.iter().enumerate().map(|(ci, (_, text))| {
                                                if ci == 0 && view != "apiKey" {
                                                    view! { <td title=text.clone() class="px-3 py-2.5 font-medium transition-colors">{text.clone()}</td> }.into_any()
                                                } else if ci == 0 {
                                                    view! { <td title=text.clone() class="px-3 py-2.5 font-mono text-xs">{text.clone()}</td> }.into_any()
                                                } else if view == "endpoint" && ci == 0 {
                                                    view! { <td title=text.clone() class="px-3 py-2.5 font-mono text-sm">{text.clone()}</td> }.into_any()
                                                } else {
                                                    view! { <td title=text.clone() class="px-3 py-2.5">{text.clone()}</td> }.into_any()
                                                }
                                            }).collect_view()}
                                            <td class="px-3 py-2.5"><Badge variant={if pending > 0 { BadgeVariant::Primary } else { BadgeVariant::Neutral }}>{provider_txt.clone()}</Badge></td>
                                            <td class="px-3 py-2.5 text-right">{fmt_int(requests)}</td>
                                            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{last_label.clone()}</td>
                                            {move || if view_mode.get() == "tokens" { view! {
                                                <>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{fmt_int(prompt)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{if cached > 0 { fmt_int(cached) } else { "—".to_string() }}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{fmt_int(completion)}</td>
                                                    <td class="px-3 py-2.5 text-right font-semibold">{fmt_int(total_tokens)}</td>
                                                </>
                                            }.into_any() } else { view! {
                                                <>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{fmt_cost(input_cost)}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{if cached_cost > 0.0 { fmt_cost(cached_cost) } else { "—".to_string() }}</td>
                                                    <td class="px-3 py-2.5 text-right text-text-muted">{fmt_cost(output_cost)}</td>
                                                    <td class="px-3 py-2.5 text-right"><span class="text-[13px] font-semibold text-warning">{fmt_cost(cost)}</span></td>
                                                </>
                                            }.into_any() }}
                                        </tr>
                                    }
                                }).collect_view().into_any() } else { view! { <></> }.into_any() }}
                                </>
                            }
                        }).collect_view()}
                        {move || if grouped.get().is_empty() { view! {
                            <tr><td colspan=total_span.get() class="px-3 py-8 text-center text-text-muted">{empty_msg()}</td></tr>
                        }.into_any() } else { view! { <></> }.into_any() }}
                    </tbody>
                </table>
            </div>
        </Card>
    }
}

#[derive(Clone)]
struct LogRow {
    datetime: String,
    model: String,
    provider: String,
    account: String,
    in_: String,
    out: String,
    status: String,
}

fn preview_logs() -> Vec<LogRow> {
    PREVIEW_LOGS
        .iter()
        .map(|l| LogRow {
            datetime: l.0.to_string(),
            model: l.1.to_string(),
            provider: l.2.to_string(),
            account: l.3.to_string(),
            in_: l.4.to_string(),
            out: l.5.to_string(),
            status: l.6.to_string(),
        })
        .collect()
}

fn log_row_from_detail(d: &Detail) -> LogRow {
    let datetime = if d.ts.is_empty() {
        String::new()
    } else {
        let replaced = d.ts.replace('T', " ");
        if replaced.chars().count() >= 19 {
            replaced.chars().take(19).collect()
        } else {
            replaced
        }
    };
    let status = match d.status.as_str() {
        "success" => "OK".to_string(),
        "error" => "FAILED".to_string(),
        other => other.to_string(),
    };
    LogRow {
        datetime,
        model: d.model.clone(),
        provider: d.provider.clone(),
        account: d.connection_id.clone(),
        in_: d.prompt.to_string(),
        out: d.completion.to_string(),
        status,
    }
}

// --- RequestLogger (tab logs; dari request-details nyata, account hanya connectionId) ---
#[component]
fn RequestLoggerView() -> impl IntoView {
    let (auto_refresh, set_auto_refresh) = signal(true);
    let (log_rows, set_log_rows) = signal(preview_logs());
    // ponytail: logs dimuat sekali dari request-details nyata; gagal pertahankan preview.
    let logs_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if logs_fired.get_untracked() {
            return;
        }
        logs_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/usage/request-details?page=1&pageSize=50").await {
                if let Some(list) = v
                    .get("details")
                    .and_then(serde_json::Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(detail_from_api)
                            .map(|d| log_row_from_detail(&d))
                            .collect::<Vec<_>>()
                    })
                {
                    set_log_rows.set(list);
                }
            }
        });
    });
    view! {
        <div class="flex flex-col gap-4">
            <div class="flex items-center justify-between">
                <h2 class="text-xl font-semibold">"Request Logs"</h2>
                <div class="flex items-center gap-2">
                    // ponytail: tanpa polling nyata; gloo-timers tidak terinstal, toggle hanya state lokal.
                    <ToggleBtn checked=auto_refresh small=true label="Auto Refresh (3s)".to_string() on_change=Callback::new(move |v: bool| set_auto_refresh.set(v)) />
                </div>
            </div>
            <Card pad=Pad::None class="overflow-hidden bg-surface-2">
                <div class="p-0 overflow-x-auto max-h-[600px] overflow-y-auto font-mono text-xs">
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
                            {move || log_rows.get().into_iter().map(|l| view! {
                                <tr class="hover:bg-primary/5 transition-colors">
                                    <td class="px-3 py-1.5 border-r border-border text-text-muted">{l.datetime.clone()}</td>
                                    <td class="px-3 py-1.5 border-r border-border font-medium">{l.model.clone()}</td>
                                    <td class="px-3 py-1.5 border-r border-border"><span class="px-1.5 py-0.5 rounded bg-surface-2 border border-border text-[10px] uppercase font-bold">{l.provider.clone()}</span></td>
                                    <td class="px-3 py-1.5 border-r border-border truncate max-w-[150px]" title=l.account.clone()>{l.account.clone()}</td>
                                    <td class="px-3 py-1.5 border-r border-border text-right text-primary">{l.in_.clone()}</td>
                                    <td class="px-3 py-1.5 border-r border-border text-right text-success">{l.out.clone()}</td>
                                    <td class=format!("px-3 py-1.5 font-bold {}", if l.status.contains("OK") { "text-success" } else if l.status.contains("FAILED") { "text-error" } else { "text-primary animate-pulse" })>{l.status.clone()}</td>
                                </tr>
                            }).collect_view()}
                        </tbody>
                    </table>
                </div>
            </Card>
            <div class="text-[10px] text-text-muted italic">"Logs are loaded from the request history database."</div>
        </div>
    }
}

// --- Drawer lokal setara shared Drawer (untuk RequestDetailsTab) ---
#[component]
fn DrawerView(
    #[prop(into)] open: Signal<bool>,
    #[prop(into, optional)] title: Option<String>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    children: ChildrenFn,
) -> impl IntoView {
    let close = on_close;
    let title_txt = title.unwrap_or_else(|| "Request Details".to_string());
    view! {
        {move || {
            open.get().then(|| {
                let close = close;
                let title_txt = title_txt.clone();
                view! {
            <div class="fixed inset-0 z-50">
                <div class="absolute inset-0 lg-scrim fade-in cursor-pointer" aria-hidden="true"
                    on:click=move |_| { if let Some(cb) = close { cb.run(()); } } />
                <div class="absolute right-0 top-0 flex h-full w-[600px] max-w-[92vw] flex-col bg-surface shadow-xl">
                    <div class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
                        <h2 class="min-w-0 truncate text-lg font-semibold text-text-main">{title_txt.clone()}</h2>
                        <button type="button" aria-label="Close" class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/[0.04] hover:text-text-main dark:hover:bg-white/8"
                            on:click=move |_| { if let Some(cb) = close { cb.run(()); } }>
                            <span class="material-symbols-outlined text-[18px]">"close"</span>
                        </button>
                    </div>
                    <div class="flex-1 overflow-y-auto p-6 custom-scrollbar">{children()}</div>
                </div>
            </div>
                }
            })
        }}
    }
}

#[derive(Clone)]
struct Detail {
    id: String,
    ts: String,
    model: String,
    provider: String,
    status: String,
    prompt: i64,
    completion: i64,
    cached: i64,
    cache_creation: i64,
    ttft: i64,
    total: i64,
    pxpipe_applied: Option<bool>,
    px_reason: String,
    px_detail: String,
    connection_id: String,
}
fn tok_i64(v: &serde_json::Value, fields: &[&str]) -> i64 {
    // ponytail: semantik || Vue (tokenDisplay) — field berikutnya hanya bila sebelumnya 0/absen.
    fields
        .iter()
        .filter_map(|f| v.get(*f).and_then(serde_json::Value::as_i64))
        .find(|x| *x != 0)
        .unwrap_or(0)
}
fn detail_from_api(v: &serde_json::Value) -> Option<Detail> {
    let tokens = v.get("tokens").cloned().unwrap_or(serde_json::json!({}));
    let latency = v.get("latency").cloned().unwrap_or(serde_json::json!({}));
    let px = v.get("pxpipe").cloned().unwrap_or(serde_json::Value::Null);
    let prompt_raw = tok_i64(&tokens, &["prompt_tokens", "input_tokens"]);
    let cached = tok_i64(&tokens, &["cached_tokens", "cache_read_input_tokens"]);
    Some(Detail {
        id: stat_text(v, "id"),
        ts: stat_text(v, "timestamp"),
        model: stat_text(v, "model"),
        provider: stat_text(v, "provider"),
        status: stat_text(v, "status"),
        prompt: prompt_raw.max(cached),
        completion: tok_i64(&tokens, &["completion_tokens", "output_tokens"]),
        cached,
        cache_creation: tok_i64(&tokens, &["cache_creation_input_tokens"]),
        ttft: tok_i64(&latency, &["ttft"]),
        total: tok_i64(&latency, &["total"]),
        pxpipe_applied: px.get("applied").and_then(serde_json::Value::as_bool),
        px_reason: stat_text(&px, "reason"),
        px_detail: stat_text(&px, "detail"),
        connection_id: stat_text(v, "connectionId"),
    })
}
// ponytail: preview lokal tampil selama loading; diganti GET /api/usage/request-details bila sukses.
fn preview_details() -> Vec<Detail> {
    vec![
    Detail {
        id: "preview-req-001".to_string(),
        ts: "2026-12-14T10:24:31.000Z".to_string(),
        model: "claude-sonnet-4-5".to_string(),
        provider: "claude".to_string(),
        status: "success".to_string(),
        prompt: 18432,
        completion: 2048,
        cached: 9216,
        cache_creation: 1024,
        ttft: 412,
        total: 2860,
        pxpipe_applied: None,
        px_reason: String::new(),
        px_detail: String::new(),
        connection_id: String::new(),
    },
    Detail {
        id: "preview-req-002".to_string(),
        ts: "2026-12-14T10:21:07.000Z".to_string(),
        model: "gpt-5-codex".to_string(),
        provider: "codex".to_string(),
        status: "success".to_string(),
        prompt: 9120,
        completion: 1344,
        cached: 4096,
        cache_creation: 0,
        ttft: 288,
        total: 1915,
        pxpipe_applied: None,
        px_reason: String::new(),
        px_detail: String::new(),
        connection_id: String::new(),
    },
    Detail {
        id: "preview-req-003".to_string(),
        ts: "2026-12-14T10:18:44.000Z".to_string(),
        model: "gemini-2.5-pro".to_string(),
        provider: "gemini".to_string(),
        status: "error".to_string(),
        prompt: 5120,
        completion: 0,
        cached: 0,
        cache_creation: 0,
        ttft: 0,
        total: 1240,
        pxpipe_applied: Some(false),
        px_reason: "no_image".to_string(),
        px_detail: "No images in request".to_string(),
        connection_id: String::new(),
    },
    Detail {
        id: "preview-req-004".to_string(),
        ts: "2026-12-14T10:15:02.000Z".to_string(),
        model: "claude-sonnet-4-5".to_string(),
        provider: "claude".to_string(),
        status: "success".to_string(),
        prompt: 24576,
        completion: 3102,
        cached: 12288,
        cache_creation: 2048,
        ttft: 505,
        total: 3420,
        pxpipe_applied: Some(true),
        px_reason: String::new(),
        px_detail: String::new(),
        connection_id: String::new(),
    },
    ]
}

fn preview_detail_providers() -> Vec<(String, String)> {
    [
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("gemini", "Gemini"),
        ("kiro", "Kiro"),
    ]
    .into_iter()
    .map(|(id, name)| (id.to_string(), name.to_string()))
    .collect()
}

fn detail_providers_from_api(v: &serde_json::Value) -> Option<Vec<(String, String)>> {
    let items = v.as_array()?;
    fn as_pair(item: &serde_json::Value) -> Option<(String, String)> {
        if let Some(s) = item.as_str() {
            return Some((s.to_string(), s.to_string()));
        }
        let obj = item.as_object()?;
        let id = obj.get("id").and_then(serde_json::Value::as_str)?;
        let name = obj
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(id);
        Some((id.to_string(), name.to_string()))
    }
    Some(items.iter().filter_map(as_pair).collect())
}
fn provider_name(providers: &[(String, String)], id: &str) -> String {
    providers
        .iter()
        .find(|(k, _)| k == id)
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| id.to_string())
}

#[component]
fn SectionView(
    icon: &'static str,
    title: &'static str,
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_toggle: Option<Callback<()>>,
    children: ChildrenFn,
) -> impl IntoView {
    view! {
        <div class="overflow-hidden rounded-lg border border-black/5 dark:border-white/5">
            <button type="button" class="flex w-full items-center justify-between bg-black/[0.02] p-3 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]" on:click=move |_| { if let Some(cb) = on_toggle { cb.run(()); } }>
                <div class="flex items-center gap-2">
                    <span class="material-symbols-outlined text-[18px] text-text-muted">{icon}</span>
                    <span class="text-sm font-semibold text-text-main">{title}</span>
                </div>
                <span class=move || format!("material-symbols-outlined text-[20px] text-text-muted transition-transform duration-200 {}", if open.get() { "rotate-90" } else { "" })>"chevron_right"</span>
            </button>
            <Show when=move || open.get()>
                <div class="border-t border-black/5 p-4 dark:border-white/5">{children()}</div>
            </Show>
        </div>
    }
}

#[component]
fn RequestDetailsTab() -> impl IntoView {
    let (page, set_page) = signal(1i64);
    let (page_size, set_page_size) = signal(20i64);
    let (provider_filter, set_provider_filter) = signal(String::new());
    let (start_date, set_start_date) = signal(String::new());
    let (end_date, set_end_date) = signal(String::new());
    let (selected_id, set_selected_id) = signal(String::new());
    let (drawer_open, set_drawer_open) = signal(false);
    let (sec_client_req, set_sec_client_req) = signal(true);
    let (sec_prov_req, set_sec_prov_req) = signal(false);
    let (sec_prov_resp, set_sec_prov_resp) = signal(false);
    let (sec_client_resp, set_sec_client_resp) = signal(true);
    let (details, set_details) = signal(preview_details());
    let (providers, set_providers) = signal(preview_detail_providers());
    let (server_total, set_server_total) = signal(-1i64);
    let (server_total_pages, set_server_total_pages) = signal(-1i64);
    // ponytail: Details dimuat sekali saat tab dibuka; pagination server menyusul hanya bila terbaca.
    let details_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if details_fired.get_untracked() {
            return;
        }
        details_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/usage/providers").await {
                if let Some(list) = detail_providers_from_api(&v) {
                    set_providers.set(list);
                }
            }
            let path = format!(
                "/api/usage/request-details?page={}&pageSize={}",
                page.get_untracked(),
                page_size.get_untracked()
            );
            if let Ok(v) = crate::api::get_json(&path).await {
                if let Some(list) = v
                    .get("details")
                    .and_then(serde_json::Value::as_array)
                    .map(|items| items.iter().filter_map(detail_from_api).collect::<Vec<_>>())
                {
                    set_details.set(list);
                }
                if let Some(pg) = v.get("pagination") {
                    if let (Some(t), Some(tp)) = (
                        pg.get("totalItems").and_then(serde_json::Value::as_i64),
                        pg.get("totalPages").and_then(serde_json::Value::as_i64),
                    ) {
                        set_server_total.set(t);
                        set_server_total_pages.set(tp.max(1));
                    }
                }
            }
        });
    });

    let filtered = Signal::derive(move || -> Vec<Detail> {
        let pf = provider_filter.get();
        let sd = start_date.get();
        let ed = end_date.get();
        details
            .get()
            .into_iter()
            .filter(|d| {
                if !pf.is_empty() && d.provider != pf {
                    return false;
                }
                if !sd.is_empty() && d.ts.as_str() < sd.as_str() {
                    return false;
                }
                if !ed.is_empty() && d.ts.as_str() > ed.as_str() {
                    return false;
                }
                true
            })
            .collect()
    });
    let has_filters = Signal::derive(move || {
        !provider_filter.get().is_empty()
            || !start_date.get().is_empty()
            || !end_date.get().is_empty()
    });
    let total_pages = Signal::derive(move || {
        let sp = server_total_pages.get();
        if sp >= 1 {
            sp
        } else {
            ((filtered.get().len() as i64) + page_size.get() - 1).max(1) / page_size.get().max(1)
        }
    });
    let paged = Signal::derive(move || -> Vec<Detail> {
        if server_total.get() >= 0 {
            filtered.get()
        } else {
            let start = (((page.get() - 1) * page_size.get()).max(0)) as usize;
            let list = filtered.get();
            list.into_iter()
                .skip(start)
                .take(page_size.get().max(1) as usize)
                .collect::<Vec<_>>()
        }
    });
    let selected = Signal::derive(move || {
        details
            .get()
            .into_iter()
            .find(|d| d.id == selected_id.get())
    });

    view! {
        <div class="flex min-w-0 flex-col gap-6">
            <Card>
                <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
                    <div class="flex min-w-0 flex-col gap-2">
                        <label for="provider-filter" class="text-sm font-medium text-text-main">"Provider"</label>
                        <select id="provider-filter" class="h-9 px-3 rounded-full lg-inset text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30 w-full min-w-0 cursor-pointer"
                            prop:value=move || provider_filter.get()
                            on:change=move |ev| { set_provider_filter.set(event_target_value(&ev)); set_page.set(1); }>
                            <option value="">"All Providers"</option>
                            {move || providers.get().into_iter().map(|(id, name)| view! { <option value=id.clone()>{name.clone()}</option> }).collect_view()}
                        </select>
                    </div>
                    <div class="flex min-w-0 flex-col gap-2">
                        <label for="start-date-filter" class="text-sm font-medium text-text-main">"Start Date"</label>
                        <input id="start-date-filter" type="datetime-local" class="h-9 px-3 rounded-full lg-inset w-full min-w-0 text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30"
                            prop:value=move || start_date.get() on:change=move |ev| { set_start_date.set(event_target_value(&ev)); set_page.set(1); } />
                    </div>
                    <div class="flex min-w-0 flex-col gap-2">
                        <label for="end-date-filter" class="text-sm font-medium text-text-main">"End Date"</label>
                        <input id="end-date-filter" type="datetime-local" class="h-9 px-3 rounded-full lg-inset w-full min-w-0 text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30"
                            prop:value=move || end_date.get() on:change=move |ev| { set_end_date.set(event_target_value(&ev)); set_page.set(1); } />
                    </div>
                    <div class="flex min-w-0 flex-col gap-2 sm:col-span-2 lg:col-span-1">
                        <span class="hidden text-sm font-medium text-text-main opacity-0 lg:block" aria-hidden="true">"Clear"</span>
                        <Btn variant=BtnVariant::Ghost disabled=Signal::derive(move || !has_filters.get()) class="w-full" on_click=Callback::new(move |_| { set_provider_filter.set(String::new()); set_start_date.set(String::new()); set_end_date.set(String::new()); set_page.set(1); })>"Clear Filters"</Btn>
                    </div>
                </div>
            </Card>

            <Card pad=Pad::None>
                <div class="overflow-x-auto">
                    <table class="w-full min-w-[880px]">
                        <thead>
                            <tr class="border-b border-black/5 dark:border-white/5">
                                <th class="p-4 text-left text-sm font-semibold text-text-main">"Timestamp"</th>
                                <th class="p-4 text-left text-sm font-semibold text-text-main">"Model"</th>
                                <th class="p-4 text-left text-sm font-semibold text-text-main">"Provider"</th>
                                <th class="p-4 text-right text-sm font-semibold text-text-main">"Input Tokens"</th>
                                <th class="p-4 text-right text-sm font-semibold text-text-main">"Cached"</th>
                                <th class="p-4 text-right text-sm font-semibold text-text-main">"Cache Creation"</th>
                                <th class="p-4 text-right text-sm font-semibold text-text-main">"Output Tokens"</th>
                                <th class="p-4 text-left text-sm font-semibold text-text-main">"Latency"</th>
                                <th class="p-4 text-center text-sm font-semibold text-text-main">"Action"</th>
                            </tr>
                        </thead>
                        <tbody>
                            {move || if paged.get().is_empty() { view! {
                                <tr><td colspan="9" class="p-8 text-center text-text-muted">"No request details found"</td></tr>
                            }.into_any() } else { paged.get().into_iter().map(|d| {
                                let ts = d.ts.clone();
                                let model = d.model.clone();
                                let prov_name = provider_name(&providers.get(), &d.provider);
                                let prompt = d.prompt;
                                let cached = d.cached;
                                let cache_creation = d.cache_creation;
                                let completion = d.completion;
                                let ttft = d.ttft;
                                let total = d.total;
                                let did = d.id.clone();
                                view! {
                                <tr class="border-b border-black/5 transition-colors last:border-b-0 hover:bg-black/[0.02] dark:border-white/5 dark:hover:bg-white/[0.02]">
                                    <td class="whitespace-nowrap p-4 text-sm text-text-main">{ts}</td>
                                    <td class="max-w-[260px] truncate p-4 font-mono text-sm text-text-main">{model}</td>
                                    <td class="max-w-[180px] truncate p-4 text-sm text-text-main"><span class="font-medium">{prov_name}</span></td>
                                    <td class="p-4 text-right font-mono text-sm text-text-main">{fmt_int(prompt)}</td>
                                    <td class="p-4 text-right font-mono text-sm text-text-main">{if cached > 0 { fmt_int(cached) } else { "—".to_string() }}</td>
                                    <td class="p-4 text-right font-mono text-sm text-text-main">{if cache_creation > 0 { fmt_int(cache_creation) } else { "—".to_string() }}</td>
                                    <td class="p-4 text-right font-mono text-sm text-text-main">{fmt_int(completion)}</td>
                                    <td class="p-4 text-sm text-text-muted">
                                        <div class="flex flex-col gap-0.5">
                                            <div>"TTFT: "<span class="font-mono">{format!("{}ms", ttft)}</span></div>
                                            <div>"Total: "<span class="font-mono">{format!("{}ms", total)}</span></div>
                                        </div>
                                    </td>
                                    <td class="p-4 text-center">
                                        <Btn variant=BtnVariant::Outline size=BtnSize::Sm on_click=Callback::new(move |_| { set_selected_id.set(did.clone()); set_drawer_open.set(true); })>"Detail"</Btn>
                                    </td>
                                </tr>
                                }
                            }).collect_view().into_any() }}
                        </tbody>
                    </table>
                </div>
                // ponytail: shared Pagination belum terport — struktur setara lokal (prev/next + page size).
                <Show when=move || !paged.get().is_empty()>
                    <div class="border-t border-black/5 dark:border-white/5">
                        <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
                            <span class="text-xs text-text-muted">{move || {
                                let st = server_total.get();
                                let total = if st >= 0 { st } else { filtered.get().len() as i64 };
                                let from = if total == 0 { 0 } else { (page.get() - 1) * page_size.get() + 1 };
                                let to = (page.get() * page_size.get()).min(total);
                                format!("Showing {from}-{to} of {total}")
                            }}</span>
                            <div class="flex items-center gap-2">
                                <select class="h-8 cursor-pointer rounded-full px-2 text-xs text-text-main lg-inset outline-none" aria-label="Items per page"
                                    prop:value=move || page_size.get().to_string()
                                    on:change=move |ev| { set_page_size.set(event_target_value(&ev).parse().unwrap_or(20)); set_page.set(1); }>
                                    {[(10, "10 / page"), (20, "20 / page"), (50, "50 / page"), (100, "100 / page")].into_iter().map(|(v, l)| view! { <option value=v.to_string()>{l}</option> }).collect_view()}
                                </select>
                                <Btn variant=BtnVariant::Outline size=BtnSize::Sm disabled=Signal::derive(move || page.get() <= 1) on_click=Callback::new(move |_| {
                                    let np = (page.get_untracked() - 1).max(1);
                                    set_page.set(np);
                                    if server_total.get_untracked() >= 0 {
                                        leptos::task::spawn_local(async move {
                                            let path = format!("/api/usage/request-details?page={np}&pageSize={}", page_size.get_untracked());
                                            if let Ok(v) = crate::api::get_json(&path).await {
                                                if let Some(list) = v.get("details").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(detail_from_api).collect::<Vec<_>>()) {
                                                    set_details.set(list);
                                                }
                                                if let Some(pg) = v.get("pagination") {
                                                    if let (Some(t), Some(tp)) = (pg.get("totalItems").and_then(serde_json::Value::as_i64), pg.get("totalPages").and_then(serde_json::Value::as_i64)) {
                                                        set_server_total.set(t);
                                                        set_server_total_pages.set(tp.max(1));
                                                    }
                                                }
                                            }
                                        });
                                    }
                                })>"Prev"</Btn>
                                <span class="text-xs text-text-muted">{move || format!("Page {} / {}", page.get(), total_pages.get())}</span>
                                <Btn variant=BtnVariant::Outline size=BtnSize::Sm disabled=Signal::derive(move || page.get() >= total_pages.get()) on_click=Callback::new(move |_| {
                                    let np = (page.get_untracked() + 1).min(total_pages.get_untracked());
                                    set_page.set(np);
                                    if server_total.get_untracked() >= 0 {
                                        leptos::task::spawn_local(async move {
                                            let path = format!("/api/usage/request-details?page={np}&pageSize={}", page_size.get_untracked());
                                            if let Ok(v) = crate::api::get_json(&path).await {
                                                if let Some(list) = v.get("details").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(detail_from_api).collect::<Vec<_>>()) {
                                                    set_details.set(list);
                                                }
                                                if let Some(pg) = v.get("pagination") {
                                                    if let (Some(t), Some(tp)) = (pg.get("totalItems").and_then(serde_json::Value::as_i64), pg.get("totalPages").and_then(serde_json::Value::as_i64)) {
                                                        set_server_total.set(t);
                                                        set_server_total_pages.set(tp.max(1));
                                                    }
                                                }
                                            }
                                        });
                                    }
                                })>"Next"</Btn>
                            </div>
                        </div>
                    </div>
                </Show>
            </Card>

            <DrawerView open=drawer_open title="Request Details".to_string() on_close=Callback::new(move |_| set_drawer_open.set(false))>
                <Show when=move || selected.get().is_some()>
                    {move || selected.get().map(|s| {
                        let sid = s.id.clone();
                        let stext = s.ts.clone();
                        let sprov = provider_name(&providers.get(), &s.provider);
                        let smodel = s.model.clone();
                        let smodel_client = smodel.clone();
                        let smodel_prov = smodel.clone();
                        let sstatus = s.status.clone();
                        let sttft = s.ttft;
                        let stotal = s.total;
                        let sprompt = s.prompt;
                        let scached = s.cached;
                        let scache_creation = s.cache_creation;
                        let scompletion = s.completion;
                        let spx = s.pxpipe_applied;
                        let spx_reason = s.px_reason.clone();
                        let spx_detail = s.px_detail.clone();
                        let pre = "max-h-[300px] max-w-full overflow-auto rounded-lg border border-black/5 bg-black/5 p-3 font-mono text-xs text-text-main dark:border-white/5 dark:bg-white/5 sm:p-4";
                        view! {
                            <div class="space-y-6">
                                <div class="grid min-w-0 grid-cols-1 gap-4 text-sm sm:grid-cols-2">
                                    <div><span class="text-text-muted">"ID:"</span>" "<span class="break-all font-mono text-text-main">{sid.clone()}</span></div>
                                    <div><span class="text-text-muted">"Timestamp:"</span>" "<span class="text-text-main">{stext.clone()}</span></div>
                                    <div><span class="text-text-muted">"Provider:"</span>" "<span class="font-medium text-text-main">{sprov.clone()}</span></div>
                                    <div><span class="text-text-muted">"Model:"</span>" "<span class="font-mono text-text-main">{smodel.clone()}</span></div>
                                    <div><span class="text-text-muted">"Status:"</span>" "<span class=format!("font-medium {}", if sstatus == "success" { "text-green-600" } else { "text-red-600" })>{sstatus.clone()}</span></div>
                                    <div><span class="text-text-muted">"Latency:"</span>" "<span class="font-mono text-text-main">{format!("TTFT {}ms / Total {}ms", sttft, stotal)}</span></div>
                                    <div><span class="text-text-muted">"Input Tokens:"</span>" "<span class="font-mono text-text-main">{fmt_int(sprompt)}</span></div>
                                    {(scached > 0).then(|| view! { <div><span class="text-text-muted">"Cached Tokens:"</span>" "<span class="font-mono text-text-main">{fmt_int(scached)}</span></div> })}
                                    {(scache_creation > 0).then(|| view! { <div><span class="text-text-muted">"Cache Creation:"</span>" "<span class="font-mono text-text-main">{fmt_int(scache_creation)}</span></div> })}
                                    <div><span class="text-text-muted">"Output Tokens:"</span>" "<span class="font-mono text-text-main">{fmt_int(scompletion)}</span></div>
                                </div>
                                {spx.map(|applied| view! {
                                    <div class="rounded-lg border border-black/5 p-4 dark:border-white/5">
                                        <div class="mb-2 flex items-center gap-2">
                                            <span class="material-symbols-outlined text-[18px] text-text-muted">"image"</span>
                                            <span class="text-sm font-semibold text-text-main">"PXPIPE"</span>
                                            <span class=format!("rounded px-2 py-0.5 text-xs {}", if applied { "bg-green-500/15 text-green-600" } else { "bg-amber-500/15 text-amber-600" })>{if applied { "Activated" } else { "Skipped" }}</span>
                                        </div>
                                        {applied.then(|| view! {
                                            <div class="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
                                                <div><span class="block text-xs text-text-muted">"Original (est.)"</span><span class="font-mono">{format!("{} tokens", fmt_int(24576))}</span></div>
                                                <div><span class="block text-xs text-text-muted">"Compressed (est.)"</span><span class="font-mono">{format!("{} tokens", fmt_int(16896))}</span></div>
                                                <div><span class="block text-xs text-text-muted">"Saved"</span><span class="font-mono text-green-600">"31%"</span></div>
                                                <div><span class="block text-xs text-text-muted">"Images"</span><span class="font-mono">"2 (84ms)"</span></div>
                                            </div>
                                        })}
                                        {(!applied).then(|| view! {
                                            <p class="text-sm text-text-muted">"Reason: "<span class="font-mono">{spx_reason.clone()}</span>" — "{spx_detail.clone()}</p>
                                        })}
                                    </div>
                                })}
                                <div class="space-y-4">
                                    <SectionView icon="input" title="1. Client Request (Input)" open=sec_client_req on_toggle=Callback::new(move |_| set_sec_client_req.update(|v| *v = !*v))>
                                        <pre class=pre>{format!("{{\n  \"model\": \"{}\"\n}}", smodel_client)}</pre>
                                    </SectionView>
                                    <SectionView icon="translate" title="2. Provider Request (Translated)" open=sec_prov_req on_toggle=Callback::new(move |_| set_sec_prov_req.update(|v| *v = !*v))>
                                        <pre class=pre>{format!("{{\n  \"model\": \"{}\"\n}}", smodel_prov)}</pre>
                                    </SectionView>
                                    <SectionView icon="data_object" title="3. Provider Response (Raw)" open=sec_prov_resp on_toggle=Callback::new(move |_| set_sec_prov_resp.update(|v| *v = !*v))>
                                        <pre class=pre>{format!("{{\"id\": \"preview-resp\"}}")}</pre>
                                    </SectionView>
                                    <SectionView icon="output" title="4. Client Response (Final)" open=sec_client_resp on_toggle=Callback::new(move |_| set_sec_client_resp.update(|v| *v = !*v))>
                                        {(sid == "preview-req-001").then(|| view! {
                                            <div class="mb-4">
                                                <h4 class="mb-2 flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-text-main opacity-70">
                                                    <span class="material-symbols-outlined text-[16px]">"psychology"</span>"Thinking Process"
                                                </h4>
                                                <pre class="max-h-[200px] max-w-full overflow-auto rounded-lg border border-amber-200 bg-amber-50 p-3 font-mono text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100 sm:p-4">"Preview thinking process for the static slice."</pre>
                                            </div>
                                        })}
                                        <h4 class="mb-2 text-xs font-semibold uppercase tracking-wide text-text-main opacity-70">"Content"</h4>
                                        <pre class=pre>"Preview response content."</pre>
                                    </SectionView>
                                </div>
                            </div>
                        }
                    })}
                </Show>
            </DrawerView>
        </div>
    }
}

// --- UsageStats overview body (shared UsageStats.vue digabung) ---
#[component]
fn UsageOverview(
    #[prop(into)] sort_by: Signal<String>,
    #[prop(into)] sort_order: Signal<String>,
    #[prop(into)] by_provider: Signal<Vec<ProviderStat>>,
    #[prop(into)] by_model: Signal<Vec<ModelStat>>,
    #[prop(into)] by_account: Signal<Vec<AccountStat>>,
    #[prop(into)] by_apikey: Signal<Vec<ApiKeyStat>>,
    #[prop(into)] by_endpoint: Signal<Vec<EndpointStat>>,
    #[prop(into)] recent: Signal<Vec<RecentReq>>,
    #[prop(into)] chart: Signal<Vec<ChartPoint>>,
    #[prop(optional, into)] totals: Option<Signal<(i64, i64, i64, i64, f64)>>,
    #[prop(optional)] on_sort: Option<Callback<String>>,
) -> impl IntoView {
    let (table_view, set_table_view) = signal("model".to_string());
    let (view_mode, set_view_mode) = signal("costs".to_string());
    view! {
        <div class="flex min-w-0 flex-col gap-6">
            <OverviewCards totals=totals.unwrap_or_else(|| Signal::derive(|| (0, 0, 0, 0, 0.0))) />
            <div class="grid min-w-0 grid-cols-1 items-stretch gap-2 lg:grid-cols-[minmax(0,2fr)_minmax(280px,1fr)]">
                <ProviderTopology />
                <RecentRequests recent=recent />
            </div>
            <UsageChart chart=chart />
            <div class="grid min-w-0 grid-cols-1 gap-2 lg:grid-cols-2">
                <ProviderBarChart providers=by_provider />
                <TopModelsChart models=by_model />
            </div>
            <div class="flex flex-col gap-3">
                <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                    <select class="h-9 w-full cursor-pointer rounded-full px-3 text-sm font-medium text-text-main lg-inset outline-none transition-colors hover:bg-black/5 focus:ring-2 focus:ring-primary/30 dark:hover:bg-white/10 sm:w-auto"
                        prop:value=move || table_view.get()
                        on:change=move |ev| set_table_view.set(event_target_value(&ev))>
                        {TABLE_OPTIONS.iter().map(|(v, l)| view! { <option value=*v>{*l}</option> }).collect_view()}
                    </select>
                    <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1 sm:flex">
                        {[("costs", "Costs"), ("tokens", "Tokens")].into_iter().map(|(v, l)| view! {
                            <button type="button" aria-pressed=move || view_mode.get() == v
                                class=move || format!("px-3 py-1 rounded-full text-sm font-medium transition-colors {}", if view_mode.get() == v { "bg-primary text-white shadow-sm" } else { "text-text-muted hover:text-text-main hover:bg-surface-2" })
                                on:click=move |_| set_view_mode.set(v.to_string())>{l}</button>
                        }).collect_view()}
                    </div>
                </div>
                <UsageTableView table_view=table_view view_mode=view_mode sort_by=sort_by sort_order=sort_order by_model=by_model by_account=by_account by_apikey=by_apikey by_endpoint=by_endpoint on_sort=Callback::new(move |f: String| { if let Some(cb) = on_sort { cb.run(f); } }) />
            </div>
        </div>
    }
}

#[component]
pub fn UsagePage() -> impl IntoView {
    // ponytail: tab asal dari URL ?tab=; static preview -> state lokal (logs hanya tercapai via props/state, bukan UI tab di Vue asal).
    let (active_tab, set_active_tab) = signal("overview".to_string());
    let (period, set_period) = signal("today".to_string());
    let (sort_by, set_sort_by) = signal("rawModel".to_string());
    let (sort_order, set_sort_order) = signal("asc".to_string());
    let (by_provider, set_by_provider) = signal(preview_by_provider());
    let (by_model, set_by_model) = signal(preview_by_model());
    let (by_account, set_by_account) = signal(preview_by_account());
    let (by_apikey, set_by_apikey) = signal(preview_by_apikey());
    let (by_endpoint, set_by_endpoint) = signal(preview_by_endpoint());
    let (recent, set_recent) = signal(preview_recent());
    let (chart, set_chart) = signal(preview_chart());
    let (totals, set_totals) = signal((0i64, 0i64, 0i64, 0i64, 0.0f64));
    // ponytail: mount + ganti periode fetch SEQUENTIAL stats lalu chart; gagal satu bagian mempertahankan data lama bagian itu.
    // ponytail: spawn langsung untuk muat awal — Effect+spawn_local di build ini tidak menyelesaikan update (pola login).
    let load_usage = move |p: String| {
        leptos::task::spawn_local(async move {
            if let Ok(stats) =
                crate::api::get_json(&format!("/api/usage/stats?period={p}")).await
            {
                if let Some(v) = by_provider_from_api(&stats) {
                    set_by_provider.set(v);
                }
                if let Some(v) = by_model_from_api(&stats) {
                    set_by_model.set(v);
                }
                if let Some(v) = by_account_from_api(&stats) {
                    set_by_account.set(v);
                }
                if let Some(v) = by_apikey_from_api(&stats) {
                    set_by_apikey.set(v);
                }
                if let Some(v) = by_endpoint_from_api(&stats) {
                    set_by_endpoint.set(v);
                }
                if let Some(v) = recent_from_api(&stats) {
                    set_recent.set(v);
                }
                set_totals.set((
                    stat_i64(&stats, "totalRequests"),
                    stat_i64(&stats, "totalPromptTokens"),
                    stat_i64(&stats, "totalCachedTokens"),
                    stat_i64(&stats, "totalCompletionTokens"),
                    stat_f64(&stats, "totalCost"),
                ));
            }
            if let Ok(chart_json) =
                crate::api::get_json(&format!("/api/usage/chart?period={p}")).await
            {
                if let Some(v) = chart_from_api(&chart_json) {
                    set_chart.set(v);
                }
            }
        });
    };
    let load_usage = StoredValue::new(load_usage);
    load_usage.get_value()("today".to_string());
    Effect::new(move |_| {
        let p = period.get();
        if p != "today" {
            load_usage.get_value()(p);
        }
    });
    let _ = PERIODS;
    let tab_options: Vec<(String, String)> = TAB_OPTIONS
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect();
    let period_options: Vec<(String, String)> = PERIODS
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect();
    view! {
        <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
            <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                <Segmented
                    value=active_tab
                    options=tab_options.clone()
                    class="w-full sm:w-auto"
                    on_change=Callback::new(move |v: String| if v != active_tab.get() { set_active_tab.set(v); })
                />
                <Show when=move || active_tab.get() == "overview">
                    <Segmented
                        value=period
                        small=true
                        options=period_options.clone()
                        class="w-full sm:w-auto"
                        on_change=Callback::new(move |v: String| set_period.set(v))
                    />
                </Show>
            </div>
            <Show when=move || active_tab.get() == "overview">
                <UsageOverview
                    sort_by=sort_by
                    sort_order=sort_order
                    by_provider=by_provider
                    by_model=by_model
                    by_account=by_account
                    by_apikey=by_apikey
                    by_endpoint=by_endpoint
                    recent=recent
                    chart=chart
                    totals=totals
                    on_sort=Callback::new(move |field: String| {
                        // ponytail: toggleSort asal menulis URL; static preview -> state lokal saja.
                        if sort_by.get() == field {
                            set_sort_order.update(|o| *o = if o == "asc" { "desc".to_string() } else { "asc".to_string() });
                        } else {
                            set_sort_by.set(field);
                            set_sort_order.set("asc".to_string());
                        }
                    })
                />
            </Show>
            <Show when=move || active_tab.get() == "logs">
                <RequestLoggerView />
            </Show>
            <Show when=move || active_tab.get() == "details">
                <RequestDetailsTab />
            </Show>
        </div>
    }
}
