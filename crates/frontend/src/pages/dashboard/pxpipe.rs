//! Port dari `pxpipe/page.vue` + `pxpipe/PxpipeClient.vue`.
//!
//! Data nyata dari GET /api/pxpipe/{status,health,stats,logs}; gagal request
//! pertahankan keadaan awal "—" (setara preview lama), tanpa data palsu.
//! Grafik SVG sepadan recharts asal; branch chart tampil bila ada tabungan > 0.

use leptos::prelude::*;
use serde_json::Value;

use super::{Btn, BtnSize, BtnVariant, Card, Pad};

const WINDOW_TABS: &[(&str, &str)] = &[
    ("today", "Today"),
    ("yesterday", "Yesterday"),
    ("last7d", "7 days"),
    ("last30d", "30 days"),
    ("all", "All time"),
];

const REASON_LABELS: &[(&str, &str)] = &[
    ("applied", "Prompt exceeded threshold"),
    ("below_threshold", "Below size threshold"),
    ("not_profitable", "Compression not profitable"),
    ("below_min_chars", "Below minimum chars"),
    ("below_min_tokens", "Below minimum tokens"),
    ("unsupported_model", "Model not in allowlist"),
    ("unsupported_format", "Non-Claude request format"),
    ("timeout", "Compression timed out"),
    ("transform_error", "Transform error"),
    ("passthrough", "Passthrough"),
    ("disabled", "Disabled"),
    ("not_installed", "Not installed"),
];

fn fmt_tokens(n: f64) -> String {
    if n >= 1_000_000.0 {
        format!("{:.2}M", n / 1_000_000.0)
    } else if n >= 1000.0 {
        format!("{:.1}K", n / 1000.0)
    } else {
        format!("{}", n as i64)
    }
}

fn fmt_uptime(ms: f64) -> String {
    if ms <= 0.0 {
        return "—".to_string();
    }
    let m = (ms / 60000.0).floor() as i64;
    let h = m / 60;
    if h > 0 {
        format!("{}h{:02}m", h, m % 60)
    } else {
        format!("{}m", m)
    }
}

fn fmt_int(v: &Value, key: &str) -> String {
    match v.get(key).and_then(Value::as_i64) {
        Some(n) => n.to_string(),
        None => "—".to_string(),
    }
}

fn fmt_time(ts: i64) -> String {
    // ponytail: toLocaleString JS -> format UTC sederhana; zona lokal browser tidak tersedia tanpa web-sys tambahan.
    let days = ts.div_euclid(86_400_000);
    let rem = ts.rem_euclid(86_400_000);
    let (h, mi, s) = (rem / 3_600_000, (rem % 3_600_000) / 60_000, (rem % 60_000) / 1000);
    // Algoritma tanggal sipil Howard Hinnant (hari sejak epoch -> Y-M-D).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

fn reason_label(reason: &str) -> &str {
    REASON_LABELS.iter().find(|(k, _)| *k == reason).map(|(_, v)| *v).unwrap_or(reason)
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

const W: f64 = 720.0;
const H: f64 = 220.0;
const PAD_L: f64 = 48.0;
const PAD_R: f64 = 8.0;
const PAD_T: f64 = 4.0;
const PAD_B: f64 = 24.0;

#[component]
pub fn PxpipePage() -> impl IntoView {
    let (window_id, set_window_id) = signal("last7d".to_string());
    let hover_index = RwSignal::new(-1i64);
    let (loading, set_loading) = signal(false);
    let status = RwSignal::new(Value::Null);
    let health = RwSignal::new(Value::Null);
    let stats = RwSignal::new(Value::Null);
    let logs = RwSignal::new(Value::Null);

    let load = move || {
        set_loading.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/pxpipe/status").await {
                status.set(v);
            }
            if let Ok(v) = crate::api::get_json("/api/pxpipe/health").await {
                health.set(v);
            }
            if let Ok(v) = crate::api::get_json("/api/pxpipe/stats").await {
                stats.set(v);
            }
            if let Ok(v) = crate::api::get_json("/api/pxpipe/logs").await {
                logs.set(v);
            }
            set_loading.set(false);
        });
    };
    let reload = Callback::new(move |_| load());
    load();

    let status_label = move || {
        let s = status.get();
        if s.is_null() {
            "—".to_string()
        } else if s.get("installed").and_then(Value::as_bool) != Some(true) {
            "Not installed".to_string()
        } else if health.get().get("healthy").and_then(Value::as_bool) == Some(true) {
            "Healthy".to_string()
        } else if s.get("running").and_then(Value::as_bool) == Some(true) {
            "Running".to_string()
        } else {
            "Stopped".to_string()
        }
    };
    let status_tone = move || {
        if health.get().get("healthy").and_then(Value::as_bool) == Some(true) {
            "text-success"
        } else if status.get().get("installed").and_then(Value::as_bool) == Some(true) {
            "text-warning"
        } else {
            "text-text-muted"
        }
    };
    let enabled_label = move || {
        if status.get().get("enabled").and_then(Value::as_bool) == Some(true) {
            "Enabled in pipeline"
        } else {
            "Disabled in pipeline"
        }
    };
    let version_label = move || match status.get().get("version").and_then(Value::as_str) {
        Some(v) if !v.is_empty() => format!("v{v}"),
        _ => "—".to_string(),
    };
    let uptime_label = move || fmt_uptime(num(&status.get(), "uptimeMs"));

    let win = move || {
        let s = stats.get();
        let key = window_id.get();
        s.get("windows").and_then(|w| w.get(&key)).cloned().unwrap_or(Value::Null)
    };
    let timeline = move || stats.get().get("timeline").and_then(Value::as_array).cloned().unwrap_or_default();
    let recent = move || {
        stats
            .get()
            .get("recent")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(50)
            .collect::<Vec<_>>()
    };
    let has_savings = move || timeline().iter().any(|d| num(d, "tokensSavedEst") > 0.0);
    let max_value = move || timeline().iter().map(|d| num(d, "tokensSavedEst")).fold(1.0f64, f64::max);
    let x_at = move |i: usize, n: usize| -> f64 {
        if n <= 1 {
            PAD_L
        } else {
            PAD_L + (i as f64 * (W - PAD_L - PAD_R)) / (n - 1) as f64
        }
    };
    let y_at = move |v: f64| -> f64 { PAD_T + (1.0 - v / max_value()) * (H - PAD_T - PAD_B) };

    let chart_view = move || {
        let data = timeline();
        let n = data.len();
        let line_path = data
            .iter()
            .enumerate()
            .map(|(i, d)| format!("{},{}", x_at(i, n), y_at(num(d, "tokensSavedEst"))))
            .reduce(|a, b| format!("{a} L{b}"))
            .map(|pts| format!("M{pts}"))
            .unwrap_or_default();
        let area_path = if line_path.is_empty() {
            String::new()
        } else {
            format!("{line_path} L{},{} L{},{} Z", x_at(n - 1, n), H - PAD_B, PAD_L, H - PAD_B)
        };
        let mv = max_value();
        let ticks = [0.0f64, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|f| (*f, fmt_tokens(mv * f)))
            .collect::<Vec<_>>();
        let labels: Vec<(usize, String)> = data
            .iter()
            .enumerate()
            .filter(|(i, _)| *i % 2 == 0 || *i + 1 == n)
            .map(|(i, d)| {
                let date = d.get("date").and_then(Value::as_str).unwrap_or("");
                (i, date.get(5..).unwrap_or(date).to_string())
            })
            .collect();
        let hi = hover_index.get();
        let hover = if hi >= 0 && (hi as usize) < n { Some(&data[hi as usize]) } else { None };
        view! {
            <svg
                viewBox=format!("0 0 {W} {H}")
                class="block h-[220px] w-full text-text-muted"
                role="img"
                aria-label="Tokens saved chart"
                on:mouseleave=move |_| hover_index.set(-1)
            >
                <defs>
                    <linearGradient id="gradPxpipe" x1="0" y1="0" x2="0" y2="1">
                        <stop offset="5%" stop-color="var(--color-success)" stop-opacity="0.25" />
                        <stop offset="95%" stop-color="var(--color-success)" stop-opacity="0" />
                    </linearGradient>
                </defs>
                {ticks.iter().map(|(f, label)| view! {
                    <line
                        x1=PAD_L.to_string()
                        x2=(W - PAD_R).to_string()
                        y1=y_at(mv * f).to_string()
                        y2=y_at(mv * f).to_string()
                        stroke="var(--color-border)"
                        stroke-dasharray="3 3"
                        stroke-opacity="0.6"
                    />
                    <text x=(PAD_L - 8.0).to_string() y=(y_at(mv * f) + 3.0).to_string() text-anchor="end" font-size="11" fill="currentColor" fill-opacity="0.6">
                        {label.clone()}
                    </text>
                }).collect_view()}
                <path d=area_path fill="url(#gradPxpipe)" stroke="none" />
                <path d=line_path fill="none" stroke="var(--color-success)" stroke-width="2" />
                {data.iter().enumerate().map(|(i, d)| view! {
                    <rect
                        x=(x_at(i, n) - 10.0).to_string()
                        y=PAD_T.to_string()
                        width="20"
                        height=(H - PAD_T - PAD_B).to_string()
                        fill="transparent"
                        on:mouseenter=move |_| hover_index.set(i as i64)
                    />
                    {let _ = d;}
                }).collect_view()}
                {labels.iter().map(|(i, label)| view! {
                    <text x=x_at(*i, n).to_string() y=(H - 6.0).to_string() text-anchor="middle" font-size="11" fill="currentColor" fill-opacity="0.6">
                        {label.clone()}
                    </text>
                }).collect_view()}
            </svg>
            {hover.map(|d| {
                let date = d.get("date").and_then(Value::as_str).unwrap_or("").to_string();
                let saved = fmt_tokens(num(d, "tokensSavedEst"));
                view! {
                    <div class="pointer-events-none rounded-xl border px-2.5 py-1.5 text-xs shadow-lg bg-surface-2 absolute">
                        <span class="font-medium">{date}</span>
                        <span class="text-text-muted">" · Tokens saved: "</span>
                        <span class="tabular-nums font-semibold">{saved}</span>
                    </div>
                }
            })}
        }
    };

    let history_rows = move || {
        recent()
            .into_iter()
            .map(|ev| {
                let applied = ev.get("applied").and_then(Value::as_bool) == Some(true);
                let ts = ev.get("ts").and_then(Value::as_i64).unwrap_or(0);
                let model = match (ev.get("provider").and_then(Value::as_str), ev.get("model").and_then(Value::as_str)) {
                    (Some(p), Some(m)) => format!("{p}/{m}"),
                    (_, Some(m)) => m.to_string(),
                    _ => "—".to_string(),
                };
                let status_text = if applied {
                    "Compressed".to_string()
                } else {
                    let r = ev.get("reason").and_then(Value::as_str).unwrap_or("");
                    reason_label(r).to_string()
                };
                let badge = if applied {
                    "bg-success/15 text-success"
                } else {
                    let r = ev.get("reason").and_then(Value::as_str).unwrap_or("");
                    if r == "transform_error" || r == "timeout" { "bg-danger/15 text-danger" } else { "bg-warning/15 text-warning" }
                };
                let saved_pct = match ev.get("savedPct").and_then(Value::as_f64) {
                    Some(p) => format!("{p}%"),
                    None => "—".to_string(),
                };
                let dur = match ev.get("durationMs").and_then(Value::as_i64) {
                    Some(d) => format!("{d}ms"),
                    None => "—".to_string(),
                };
                let detail = ev.get("detail").and_then(Value::as_str).unwrap_or("").to_string();
                view! {
                    <tr class="border-b border-border/50">
                        <td class="py-1.5 pr-3 whitespace-nowrap text-text-muted">{fmt_time(ts)}</td>
                        <td class="py-1.5 pr-3 font-mono text-xs">{model}</td>
                        <td class="py-1.5 pr-3 text-right font-mono text-xs">{if applied { fmt_tokens(num(&ev, "tokensBeforeEst")) } else { "—".to_string() }}</td>
                        <td class="py-1.5 pr-3 text-right font-mono text-xs">{if applied { fmt_tokens(num(&ev, "tokensAfterEst")) } else { "—".to_string() }}</td>
                        <td class="py-1.5 pr-3 text-right font-mono text-xs text-success">{if applied { fmt_tokens(num(&ev, "tokensSavedEst")) } else { "—".to_string() }}</td>
                        <td class="py-1.5 pr-3 text-right font-mono text-xs">{if applied { saved_pct } else { "—".to_string() }}</td>
                        <td class="py-1.5 pr-3 text-right font-mono text-xs">{dur}</td>
                        <td class="py-1.5">
                            <span class=format!("text-xs px-2 py-0.5 rounded {badge}") title=detail>
                                {status_text}
                            </span>
                        </td>
                    </tr>
                }
            })
            .collect_view()
    };

    let install_log = move || {
        logs.get()
            .get("installLog")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    };

    view! {
        <div class="p-6 max-w-3xl mx-auto">
            <div class="space-y-6 p-6">
                <div class="flex items-center justify-between flex-wrap gap-3">
                    <h2 class="text-lg font-semibold flex items-center gap-2">
                        <span class="material-symbols-outlined text-primary">"image"</span>
                        "PXPIPE Dashboard"
                    </h2>
                    <div class="flex items-center gap-2">
                        <a href="/dashboard/token-saver" class="text-xs text-primary underline hover:opacity-80">
                            "Token Saver settings"
                        </a>
                        <Btn size=BtnSize::Sm variant=BtnVariant::Ghost disabled=move || loading.get() on_click=reload>
                            {move || if loading.get() { "Refreshing…" } else { "Refresh" }}
                        </Btn>
                    </div>
                </div>

                <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3">
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Status"</p>
                        <p class=move || format!("text-xl font-semibold mt-1 {}", status_tone())>{status_label}</p>
                        <p class="text-xs text-text-muted mt-0.5">{enabled_label}</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Version"</p>
                        <p class="text-xl font-semibold mt-1">{version_label}</p>
                        <p class="text-xs text-text-muted mt-0.5">"pxpipe-proxy"</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Uptime"</p>
                        <p class="text-xl font-semibold mt-1">{uptime_label}</p>
                        <p class="text-xs text-text-muted mt-0.5">"module loaded"</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Requests"</p>
                        <p class="text-xl font-semibold mt-1">{move || fmt_int(&win(), "requests")}</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Compressed"</p>
                        <p class="text-xl font-semibold mt-1 text-success">{move || fmt_int(&win(), "compressed")}</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Bypassed"</p>
                        <p class="text-xl font-semibold mt-1">{move || fmt_int(&win(), "bypassed")}</p>
                    </Card>
                </div>

                <Card pad=Pad::Sm>
                    <div class="flex items-center justify-between flex-wrap gap-3 mb-4">
                        <h3 class="font-medium">"Token savings (estimated)"</h3>
                        <div class="flex items-center gap-1 rounded-full lg-inset p-1">
                            {WINDOW_TABS.iter().map(|(id, label)| {
                                let id_owned = id.to_string();
                                let label_owned = label.to_string();
                                view! {
                                    <button
                                        type="button"
                                        aria-pressed={let io = id_owned.clone(); move || window_id.get() == io}
                                        class={let io2 = id_owned.clone(); move || {
                                            format!(
                                                "px-3 py-1 rounded-full text-xs font-medium transition-colors {}",
                                                if window_id.get() == io2 {
                                                    "bg-[#e56a4a] text-white shadow-sm"
                                                } else {
                                                    "text-text-muted hover:text-text-main hover:bg-surface-2"
                                                }
                                            )
                                        }}
                                        on:click={
                                            let id2 = id.to_string();
                                            move |_| set_window_id.set(id2.clone())
                                        }
                                    >
                                        {label_owned}
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    </div>
                    <div class="grid grid-cols-2 md:grid-cols-4 gap-4 text-center">
                        <div>
                            <p class="text-xs text-text-muted">"Original tokens"</p>
                            <p class="text-lg font-semibold">{move || fmt_tokens(num(&win(), "tokensBeforeEst"))}</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"After PXPIPE"</p>
                            <p class="text-lg font-semibold">{move || fmt_tokens(num(&win(), "tokensAfterEst"))}</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"Saved"</p>
                            <p class="text-lg font-semibold text-success">{move || fmt_tokens(num(&win(), "tokensSavedEst"))}</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"Reduction"</p>
                            <p class="text-lg font-semibold text-success">{move || match win().get("savedPct").and_then(Value::as_f64) { Some(p) => format!("{p}%"), None => "—".to_string() }}</p>
                        </div>
                    </div>
                    <p class="text-xs text-text-muted mt-3">
                        {move || {
                            let w = win();
                            if w.is_null() {
                                "Estimates from body size before/after imaging; billed usage per request (recorded on the Usage page) remains the ground truth. Images generated: — · avg compression time: — · errors: —".to_string()
                            } else {
                                format!(
                                    "Estimates from body size before/after imaging; billed usage per request (recorded on the Usage page) remains the ground truth. Images generated: {} · avg compression time: {}ms · errors: {}",
                                    fmt_int(&w, "imagesGenerated"),
                                    fmt_int(&w, "avgCompressionMs"),
                                    fmt_int(&w, "errors"),
                                )
                            }
                        }}
                    </p>
                </Card>

                <Card pad=Pad::Sm>
                    <h3 class="font-medium mb-3">"Tokens saved — last 30 days"</h3>
                    <div class="relative">
                        {move || if has_savings() {
                            view! { <div>{chart_view()}</div> }.into_any()
                        } else {
                            view! {
                                <div class="h-32 flex items-center justify-center text-text-muted text-sm">
                                    "No savings recorded yet — enable PXPIPE in the Token Saver and route a large Claude-format request."
                                </div>
                            }.into_any()
                        }}
                    </div>
                </Card>

                <Card pad=Pad::Sm>
                    <h3 class="font-medium mb-3">"History"</h3>
                    <div class="overflow-x-auto">
                        <table class="w-full text-sm">
                            <thead>
                                <tr class="text-left text-xs text-text-muted border-b border-border">
                                    <th class="py-2 pr-3">"Time"</th>
                                    <th class="py-2 pr-3">"Model"</th>
                                    <th class="py-2 pr-3 text-right">"Original"</th>
                                    <th class="py-2 pr-3 text-right">"Compressed"</th>
                                    <th class="py-2 pr-3 text-right">"Saved"</th>
                                    <th class="py-2 pr-3 text-right">"%"</th>
                                    <th class="py-2 pr-3 text-right">"Duration"</th>
                                    <th class="py-2">"Status"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {history_rows}
                                {move || recent().is_empty().then(|| view! {
                                    <tr>
                                        <td colspan="8" class="py-6 text-center text-text-muted text-sm">"No PXPIPE activity yet"</td>
                                    </tr>
                                })}
                            </tbody>
                        </table>
                    </div>
                </Card>

                <Card pad=Pad::Sm>
                    <h3 class="font-medium mb-3">"PXPIPE Logs"</h3>
                    {move || match install_log() {
                        Some(log) => view! {
                            <pre class="rounded bg-black/5 dark:bg-white/5 p-3 text-xs font-mono overflow-x-auto max-h-64 overflow-y-auto whitespace-pre-wrap">{log}</pre>
                        }.into_any(),
                        None => view! { <p class="text-sm text-text-muted">"No install log yet."</p> }.into_any(),
                    }}
                </Card>
            </div>
        </div>
    }
}
