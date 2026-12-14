//! Port statis 1:1 dari `mitm/MitmPageClient.vue` + `MitmServerCard.vue` +
//! `MitmToolCard.vue` (digabung dari folder cli-tools).
//!
//! ponytail: baseUrl dari GET /api/settings nyata fallback preview; apiKey tetap preview (settings tak punya field key).
//! Status MITM hardcoded stopped (serverRunning=false, dnsActive=false).
//! Start/Stop/Trust Cert/Start DNS asal memanggil API + sudo — disabled/no-op, tanpa sukses palsu. Accordion
//! expand tool lokal dipertahankan.

use leptos::prelude::*;

use super::tools::{copy_local, ToolImage, MITM_TOOLS, PREVIEW_API_KEY, PREVIEW_BASE_URL};
use super::{Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Pad};

/// Port dari `cli-tools/components/MitmServerCard.vue`.
#[component]
#[allow(non_snake_case)]
fn MitmServerCard() -> impl IntoView {
    let (base_url, set_base_url) = signal(PREVIEW_BASE_URL.to_string());
    let (api_key, set_api_key) = signal(PREVIEW_API_KEY.to_string());
    // ponytail: settings tak punya field api key yang aman ditampilkan; api_key dipertahankan dari preview.
    let settings_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if settings_fired.get_untracked() {
            return;
        }
        settings_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/settings").await {
                if v.is_object() {
                    if let Some(base) = v
                        .get("mitmRouterBaseUrl")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        set_base_url.set(base.to_string());
                    }
                }
            }
        });
    });
    let steps: &[(&str, bool)] = &[("Cert", false), ("DNS", false), ("Server", false)];
    view! {
        <Card pad=Pad::Sm class="border-primary/20 bg-primary/5">
            <div class="flex flex-col gap-3">
                <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                    <div class="flex min-w-0 flex-wrap items-center gap-2">
                        <span class="material-symbols-outlined text-primary text-[20px]">"security"</span>
                        <span class="font-semibold text-sm text-text-main">"MITM Server"</span>
                        <Badge variant=BadgeVariant::Default>"Stopped"</Badge>
                    </div>
                    <div class="flex flex-wrap items-center gap-1 text-xs text-text-muted" data-i18n-skip="true">
                        {steps.iter().map(|(label, ok)| view! {
                            <span class=format!("flex items-center gap-0.5 px-1.5 py-0.5 rounded {}", if *ok { "text-green-700" } else { "text-text-muted" })>
                                <span class="material-symbols-outlined text-[12px]">{if *ok { "check_circle" } else { "cancel" }}</span>{*label}
                            </span>
                        }).collect_view()}
                    </div>
                </div>
                <div class="px-2 py-2 rounded-lg bg-surface/50 border border-border/50 flex flex-col gap-2">
                    <p class="text-[11px] text-text-muted leading-relaxed">
                        <span class="font-medium text-text-main">"Purpose:"</span>" Use Antigravity IDE & GitHub Copilot → with ANY provider/model from 9Router"
                    </p>
                    <p class="text-[11px] text-text-muted leading-relaxed">
                        <span class="font-medium text-text-main">"How it works:"</span>" Antigravity/Copilot IDE request → DNS redirect to localhost:443 → MITM proxy intercepts → 9Router → response to Antigravity/Copilot"
                    </p>
                </div>
                <div class="flex flex-col gap-2">
                    <div class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                        <span class="text-xs font-medium text-text-muted sm:text-right">"9Router Base URL"</span>
                        <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">"arrow_forward"</span>
                        <input type="text" placeholder=PREVIEW_BASE_URL prop:value=move || base_url.get() on:input=move |ev| set_base_url.set(event_target_value(&ev)) class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 disabled:opacity-50" />
                    </div>
                    <div class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                        <span class="text-xs font-medium text-text-muted sm:text-right">"API Key"</span>
                        <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">"arrow_forward"</span>
                        <input type="text" placeholder="sk_9router (default)" prop:value=move || api_key.get() on:input=move |ev| set_api_key.set(event_target_value(&ev)) list="mitm-api-keys" class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
                        <datalist id="mitm-api-keys"><option value=PREVIEW_API_KEY>"Default"</option></datalist>
                    </div>
                </div>
                <div class="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center" data-i18n-skip="true">
                    // ponytail: Start Server asal memanggil API MITM + sudo — disabled/no-op di slice statis.
                    <button type="button" disabled title="MITM server belum tersedia di preview statis" class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/30 bg-primary/10 px-4 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/20 disabled:cursor-not-allowed disabled:opacity-50 sm:w-auto sm:py-1.5">
                        <span class="material-symbols-outlined text-[16px]">"play_circle"</span>"Start Server"
                    </button>
                    // ponytail: Trust Cert/Stop Server asal memanggil API MITM — tidak dirender karena status stopped; Start tetap disabled.
                    <Btn variant=BtnVariant::Ghost size=BtnSize::Sm disabled=true>"Trust Cert"</Btn>
                </div>
            </div>
        </Card>
    }
}

/// Port dari `mitm/MitmPageClient.vue` (accordion per tool dari `MitmToolCard.vue`).
#[component]
#[allow(non_snake_case)]
pub fn MitmPage() -> impl IntoView {
    let (expanded, set_expanded) = signal(None::<&'static str>);
    let copied = RwSignal::new(None::<String>);
    let tools = MITM_TOOLS
        .iter()
        .map(|tool| {
            let tid = tool.id;
            let is_open = move || expanded.get() == Some(tid);
            let mappings = tool
                .default_models
                .iter()
                .take(8)
                .map(|m| {
                    view! {
                        <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[9rem_auto_1fr_auto] sm:items-center sm:gap-2">
                            <span class="text-xs font-medium text-text-muted sm:text-right">{m.1}</span>
                            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">"arrow_forward"</span>
                            <input type="text" placeholder="provider/model-id" disabled class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 opacity-50 cursor-not-allowed" />
                            // ponytail: model picker asal memuat katalog live; slice statis -> Select disabled.
                            <button type="button" disabled title="Aktifkan DNS dulu untuk mengedit mapping (non-operasional di preview statis)" class="h-9 rounded-full px-3 text-xs transition-colors opacity-50 cursor-not-allowed border-border">"Select"</button>
                        </div>
                    }
                })
                .collect_view();
            let hosts = (!tool.mitm_domain.is_empty()).then(|| {
                let domain = tool.mitm_domain;
                view! {
                    <div class="mt-2 rounded-md border border-border bg-surface/50 px-2 py-1.5">
                        <p class="text-[10px] font-medium tracking-wide text-text-main/80 mb-1">"Edit hosts file manually to add the following entries:"</p>
                        <ul class="list-none space-y-0.5 font-mono text-[10px] text-text-muted break-all">
                            <li>"127.0.0.1 "{domain}</li>
                        </ul>
                    </div>
                }
            });
            view! {
                <Card pad=Pad::Xs class="overflow-hidden">
                    <button type="button" class="flex w-full items-start justify-between gap-3 hover:cursor-pointer sm:items-center text-left" aria-expanded=is_open on:click=move |_| set_expanded.update(|v| *v = if *v == Some(tid) { None } else { Some(tid) })>
                        <div class="flex min-w-0 items-center gap-3">
                            <div class="size-8 flex items-center justify-center shrink-0">
                                <ToolImage src=tool.image.to_string() alt=tool.name.to_string() />
                            </div>
                            <div class="min-w-0">
                                <div class="flex flex-wrap items-center gap-2">
                                    <h3 class="font-medium text-sm">{tool.name}</h3>
                                    <Badge variant=BadgeVariant::Default>"Server off"</Badge>
                                </div>
                                <p class="text-xs text-text-muted sm:truncate">"Intercept "{tool.name}" requests via MITM proxy"</p>
                            </div>
                        </div>
                        <span class=move || format!("material-symbols-outlined text-text-muted text-[20px] transition-transform {}", if is_open() { "rotate-180" } else { "" })>"expand_more"</span>
                    </button>
                    <div class="mt-4 pt-4 border-t border-border flex flex-col gap-4" style:display=move || if is_open() { "flex" } else { "none" }>
                            {hosts}
                            <div class="flex flex-col gap-0.5 text-[11px] text-text-muted px-1">
                                <p>"Toggle DNS to redirect "{tool.name}" traffic through 9Router via MITM."</p>
                                <p class="text-amber-700 text-[10px] mt-1">"⚠️ Enable DNS to edit model mappings"</p>
                            </div>
                            <div class="flex flex-col gap-2">{mappings}</div>
                            <div class="flex flex-col gap-2 sm:items-start">
                                // ponytail: Start DNS asal memanggil API + menulis hosts — disabled di slice statis.
                                <button type="button" disabled title="MITM DNS belum tersedia di preview statis" class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/30 bg-primary/10 px-4 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/20 disabled:cursor-not-allowed disabled:opacity-50 sm:w-auto sm:py-1.5">
                                    <span class="material-symbols-outlined text-[16px]">"play_circle"</span>"Start DNS"
                                </button>
                                <button type="button" class="text-[11px] text-primary hover:underline" on:click={
                                    let h = format!("127.0.0.1 {}", tool.mitm_domain);
                                    move |_| copy_local(&h, copied, "hosts")
                                }>"Copy hosts entry (local)"</button>
                            </div>
                    </div>
                </Card>
            }
        })
        .collect_view();
    view! {
        <div class="flex w-full flex-col gap-6">
            <div class="flex items-start gap-2 px-3 py-2 rounded-[12px] bg-amber-500/10 border border-amber-500/30">
                <span aria-hidden="true" class="material-symbols-outlined text-[16px] text-amber-600 dark:text-amber-400 mt-0.5 shrink-0">"warning"</span>
                <p class="text-xs text-amber-600 dark:text-amber-300 leading-relaxed">
                    "MITM intercepts HTTPS traffic of IDE tools (Antigravity, GitHub Copilot, Kiro) via local CA to redirect requests to your providers. May violate ToS → account ban. Use at your own risk."
                </p>
            </div>
            <MitmServerCard />
            <div class="grid gap-3 sm:gap-4">{tools}</div>
            <span class="sr-only">{move || copied.get().clone().unwrap_or_default()}</span>
        </div>
    }
}
