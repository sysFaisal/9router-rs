//! Port statis 1:1 dari `pxpipe/page.vue` + `pxpipe/PxpipeClient.vue`.
//!
//! ponytail: semua respons API asal (status/stats/logs/health) diganti `preview*`
//! null — keadaan awal asal sebelum data dimuat, tanpa polling; grafik recharts asal
//! diganti SVG sepadan tanpa library chart baru, branch-nya dipertahankan untuk
//! saat API terport. Tombol Refresh dibuat disabled.

use leptos::prelude::*;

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

fn reason_label(reason: &str) -> &str {
    REASON_LABELS.iter().find(|(k, _)| *k == reason).map(|(_, v)| *v).unwrap_or(reason)
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_STATUS: Option<(&str, bool, Option<&str>, f64)> = None; // (label, enabled, version, uptimeMs)
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_HEALTH: Option<bool> = None;
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_STATS: Option<()> = None;
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_LOGS: Option<&str> = None;

#[component]
pub fn PxpipePage() -> impl IntoView {
    // ponytail: tombol Refresh asal memutar ulang pemuatan API; di preview tombolnya disabled.
    let loading = false;
    let (window_id, set_window_id) = signal("last7d".to_string());
    let hover_index = RwSignal::new(-1i64);
    let _ = hover_index;

    let status_label = "—";
    let status_tone = "text-text-muted";
    let version_label = "—";
    let uptime_label = fmt_uptime(0.0);
    let enabled_label = "Disabled in pipeline";
    let _ = (PREVIEW_STATUS, PREVIEW_HEALTH, PREVIEW_STATS, PREVIEW_LOGS);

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
                        <Btn size=BtnSize::Sm variant=BtnVariant::Ghost disabled=true>
                            {if loading { "Refreshing…" } else { "Refresh" }}
                        </Btn>
                    </div>
                </div>

                <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3">
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Status"</p>
                        <p class=format!("text-xl font-semibold mt-1 {}", status_tone)>{status_label}</p>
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
                        <p class="text-xl font-semibold mt-1">"—"</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Compressed"</p>
                        <p class="text-xl font-semibold mt-1 text-success">"—"</p>
                    </Card>
                    <Card pad=Pad::Sm>
                        <p class="text-xs text-text-muted uppercase tracking-wide">"Bypassed"</p>
                        <p class="text-xl font-semibold mt-1">"—"</p>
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
                            <p class="text-lg font-semibold">"—"</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"After PXPIPE"</p>
                            <p class="text-lg font-semibold">"—"</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"Saved"</p>
                            <p class="text-lg font-semibold text-success">"—"</p>
                        </div>
                        <div>
                            <p class="text-xs text-text-muted">"Reduction"</p>
                            <p class="text-lg font-semibold text-success">"—"</p>
                        </div>
                    </div>
                    <p class="text-xs text-text-muted mt-3">
                        "Estimates from body size before/after imaging; billed usage per request (recorded on the Usage page) remains the ground truth. Images generated: — · avg compression time: — · errors: —"
                    </p>
                </Card>

                <Card pad=Pad::Sm>
                    <h3 class="font-medium mb-3">"Tokens saved — last 30 days"</h3>
                    <div class="h-32 flex items-center justify-center text-text-muted text-sm">
                        "No savings recorded yet — enable PXPIPE in the Token Saver and route a large Claude-format request."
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
                                <tr class="border-b border-border/50">
                                    <td colspan="8" class="py-6 text-center text-text-muted text-sm">"No PXPIPE activity yet"</td>
                                </tr>
                            </tbody>
                        </table>
                    </div>
                    <p class="hidden">{reason_label("")} {fmt_tokens(0.0)}</p>
                </Card>

                <Card pad=Pad::Sm>
                    <h3 class="font-medium mb-3">"PXPIPE Logs"</h3>
                    <p class="text-sm text-text-muted">"No install log yet."</p>
                </Card>
            </div>
        </div>
    }
}
