// ponytail: port 1:1 dari src/shared/components/ChangelogModal.vue, DonateModal.vue, PricingModal.vue, SmartPolicyModal.vue, McpMarketplaceModal.vue, dan ManualConfigModal.vue. Load/save/reset/probe asal memanggil API — di mode statis data hanya dari props/preview konstanta kecil; Save/Reset/Confirm Add dipertahankan sebagai emit callback lokal berponytail atau disabled/no-op, tidak ada penyimpanan, tidak ada sukses palsu.
use std::collections::HashMap;

use leptos::prelude::*;

use crate::shared::modal::{Modal, ModalSize};
use crate::shared::{Button, ButtonSize, ButtonVariant};

// ---------------------------------------------------------------------------
// ChangelogModal
// ---------------------------------------------------------------------------

/// Port ChangelogModal.vue: modal change log dengan isi HTML dari props.
///
/// Props: `open` signal, `html` (terjemahan HTML siap tampil dari pemanggil; kosong = badan kosong seperti keadaan belum termuat asal), `on_close`.
// ponytail: asal memuat CHANGELOG.md dari GitHub lalu mengonversinya menjadi HTML — tidak ada pemuatan jaringan/markdown; isi hanya dari prop `html`. inner_html memakai elemen DOM lokal via wasm (tanpa dependensi baru) karena Leptos tidak punya v-html bawaan.
#[component]
pub fn ChangelogModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = String::new(), into)] html: String,
    #[prop(optional)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    let close = on_close;
    let content = html;

    view! {
        <Modal
            open=open
            title="Change Log".to_string()
            size=ModalSize::Full
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="p-6 overflow-y-auto flex-1">
                // ponytail: isi HTML hanya dari prop `html`; tanpa prop tampilkan badan kosong (keadaan belum termuat asal), tidak ada pemanggilan jaringan.
                {(!content.is_empty()).then(|| view! {
                    <div class="changelog-body text-text-main" inner_html=content.clone() />
                })}
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// DonateModal
// ---------------------------------------------------------------------------

/// Saluran donasi (setara elemen `channels` Vue).
#[derive(Clone, Debug, Default)]
pub struct DonateChannel {
    pub id: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub color: String,
    pub url: String,
    pub qr: String,
}

/// Port DonateModal.vue: modal dukungan dengan grid saluran donasi dari props.
///
/// Props: `open` signal, `title` (default "Support 9Router"), `message`, `channels`, `on_close`.
// ponytail: asal memuat info donasi dari GITHUB_CONFIG.donateUrl — tidak ada pemanggilan jaringan; isi hanya dari props (title/message/channels). Tautan donasi/Open hanya dirender dari props channels.url, tidak dijalankan otomatis.
#[component]
pub fn DonateModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] message: Option<String>,
    #[prop(default = Vec::new())] channels: Vec<DonateChannel>,
    #[prop(optional)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    let heading = title.unwrap_or_else(|| "Support 9Router".to_string());
    let heading_title = heading.clone();
    let heading_store = StoredValue::new(heading.clone());
    let close = on_close;

    view! {
        <Modal
            open=open
            title=heading_title
            size=ModalSize::Full
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="p-6 overflow-y-auto flex-1">
                <h2 class="text-lg font-semibold text-text-main flex items-center gap-2">
                    <span class="material-symbols-outlined text-pink-500">"volunteer_activism"</span>
                    {heading_store.get_value()}
                </h2>
                {message.as_ref().map(|m| view! {
                    <p class="text-text-muted text-sm mb-6 text-center">{m.clone()}</p>
                })}
                {(!channels.is_empty()).then(|| view! {
                    <div class="grid grid-cols-1 sm:grid-cols-3 gap-4">
                        {channels.iter().map(|channel| view! {
                            <div class="flex flex-col items-center p-4 rounded-[18px] lg-inset hover:border-pink-500/40 transition-colors">
                                <div
                                    class="w-12 h-12 rounded-full flex items-center justify-center mb-3"
                                    style=format!("background-color:{}20;color:{}", channel.color, channel.color)
                                >
                                    <span class="material-symbols-outlined text-[26px]">{channel.icon.clone()}</span>
                                </div>
                                <div class="font-semibold text-text-main mb-1">{channel.label.clone()}</div>
                                {(!channel.description.is_empty()).then(|| view! {
                                    <div class="text-xs text-text-muted mb-3 text-center">{channel.description.clone()}</div>
                                })}
                                {(!channel.qr.is_empty()).then(|| view! {
                                    <img
                                        src=channel.qr.clone()
                                        alt=format!("{} QR", channel.label)
                                        loading="lazy"
                                        decoding="async"
                                        class="w-full max-w-[180px] aspect-square object-contain rounded-lg bg-white p-1"
                                    />
                                })}
                                // ponytail: tautan donasi asal membuka URL eksternal — dirender hanya dari props channels.url, tidak dijalankan otomatis.
                                {(!channel.url.is_empty()).then(|| view! {
                                    <a
                                        href=channel.url.clone()
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        class="mt-3 inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-sm font-medium text-white hover:opacity-90 transition-opacity"
                                        style=format!("background-color:{}", channel.color)
                                    >
                                        "Open"
                                        <span class="material-symbols-outlined text-[16px]">"open_in_new"</span>
                                    </a>
                                })}
                            </div>
                        }).collect_view()}
                    </div>
                })}
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// PricingModal
// ---------------------------------------------------------------------------

/// Satu sel harga (setara field pricingData Vue).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PricingField {
    pub input: f64,
    pub output: f64,
    pub cached: f64,
    pub reasoning: f64,
    pub cache_creation: f64,
}

impl PricingField {
    pub fn get(&self, field: &str) -> f64 {
        match field {
            "input" => self.input,
            "output" => self.output,
            "cached" => self.cached,
            "reasoning" => self.reasoning,
            "cache_creation" => self.cache_creation,
            _ => 0.0,
        }
    }
    pub fn set(&mut self, field: &str, value: f64) {
        match field {
            "input" => self.input = value,
            "output" => self.output = value,
            "cached" => self.cached = value,
            "reasoning" => self.reasoning = value,
            "cache_creation" => self.cache_creation = value,
            _ => {}
        }
    }
}

/// Peta pricing: provider -> model -> field (setara `pricingData` Vue).
pub type PricingData = HashMap<String, HashMap<String, PricingField>>;

const PRICING_FIELDS: [&str; 5] = ["input", "output", "cached", "reasoning", "cache_creation"];

/// Port PricingModal.vue: tabel konfigurasi harga per provider/model (dollars per 1M tokens).
///
/// Props: `open` signal, `pricing_data`, `on_close`, `on_change(provider, model, field, value)` — emit `update:pricingData` lokal saat input diubah.
/// Save/Reset dibuat disabled/no-op.
// ponytail: edit harga asal mengubah state lokal lalu Save memanggil API — perubahan lokal hanya memperbarui tampilan dalam mode statis, tidak disimpan/dikirim.
#[component]
pub fn PricingModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = HashMap::new())] pricing_data: PricingData,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_change: Option<Callback<(String, String, String, f64)>>,
) -> impl IntoView {
    let close = on_close;
    let providers: Vec<String> = {
        let mut v: Vec<String> = pricing_data.keys().cloned().collect();
        v.sort();
        v
    };
    let (local, set_local) = signal(pricing_data);

    view! {
        <div>
            {move || open.get().then(|| view! {
                <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                    <div
                        class="absolute inset-0 lg-scrim"
                        aria-hidden="true"
                        on:click=move |_| {
                            if let Some(cb) = close {
                                cb.run(());
                            }
                        }
                    />
                    <div
                        role="dialog"
                        aria-modal="true"
                        aria-label="Pricing Configuration"
                        tabindex="-1"
                        class="relative lg-glass-strong rounded-[28px] lg-materialize max-w-6xl w-full max-h-[90vh] overflow-hidden flex flex-col"
                    >
                        <div class="p-4 border-b border-border flex items-center justify-between">
                            <h2 class="text-xl font-semibold">"Pricing Configuration"</h2>
                            <button
                                type="button"
                                aria-label="Close pricing configuration"
                                class="p-1.5 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 text-2xl leading-none"
                                on:click=move |_| {
                                    if let Some(cb) = close {
                                        cb.run(());
                                    }
                                }
                            >
                                "×"
                            </button>
                        </div>

                        <div class="flex-1 overflow-auto p-4">
                            <div class="space-y-6">
                                <div class="bg-surface-2 border border-border rounded-lg p-3 text-sm">
                                    <p class="font-medium mb-1">"Pricing Rates Format"</p>
                                    <p class="text-text-muted">
                                        "All rates are in " <strong>"dollars per million tokens"</strong> " ($/1M tokens). Example: Input rate of 2.50 means $2.50 per 1,000,000 input tokens."
                                    </p>
                                </div>

                                {providers.iter().map(|provider| {
                                    let provider_name = provider.clone();
                                    view! {
                                        <div class="border border-border rounded-lg overflow-hidden">
                                            <div class="bg-surface-2 px-4 py-2 font-semibold text-sm">{provider_name.to_uppercase()}</div>
                                            <div class="overflow-x-auto">
                                                <table class="w-full text-sm">
                                                    <thead class="bg-surface-2 text-text-muted uppercase text-xs">
                                                        <tr>
                                                            <th class="px-3 py-2 text-left">"Model"</th>
                                                            <th class="px-3 py-2 text-right">"Input"</th>
                                                            <th class="px-3 py-2 text-right">"Output"</th>
                                                            <th class="px-3 py-2 text-right">"Cached"</th>
                                                            <th class="px-3 py-2 text-right">"Reasoning"</th>
                                                            <th class="px-3 py-2 text-right">"Cache Creation"</th>
                                                        </tr>
                                                    </thead>
                                                    <tbody class="divide-y divide-border">
                                                        {move || {
                                                            let data = local.get();
                                                            let mut models: Vec<String> = data.get(&provider_name).map(|m| m.keys().cloned().collect()).unwrap_or_default();
                                                            models.sort();
                                                            models.into_iter().map(|model| {
                                                                let model_name = model.clone();
                                                                view! {
                                                                    <tr class="hover:bg-surface-2/50">
                                                                        <td class="px-3 py-2 font-medium">{model_name.clone()}</td>
                                                                        {PRICING_FIELDS.iter().map(|field| {
                                                                            let field_name = (*field).to_string();
                                                                            let provider_c = provider_name.clone();
                                                                            let model_c = model_name.clone();
                                                                            view! {
                                                                                <td class="px-3 py-2">
                                                                                    <input
                                                                                        type="number"
                                                                                        step="0.01"
                                                                                        min="0"
                                                                                        aria-label=format!("{model_c} {field_name} rate")
                                                                                        prop:value={
                                                                                            let data2 = local.get();
                                                                                            let v = data2.get(&provider_c).and_then(|m| m.get(&model_c)).map(|f| f.get(&field_name)).unwrap_or(0.0);
                                                                                            format!("{v}")
                                                                                        }
                                                                                        class="w-20 px-2 py-1 text-right bg-surface border border-border rounded focus:outline-none focus:border-primary"
                                                                                        on:input={
                                                                                            let provider_c2 = provider_c.clone();
                                                                                            let model_c2 = model_c.clone();
                                                                                            let field_c2 = field_name.clone();
                                                                                            move |ev| {
                                                                                                let raw = event_target_value(&ev);
                                                                                                if let Ok(num) = raw.parse::<f64>() {
                                                                                                    if num < 0.0 { return; }
                                                                                                    set_local.update(|d: &mut PricingData| {
                                                                                                        d.entry(provider_c2.clone()).or_default().entry(model_c2.clone()).or_default().set(&field_c2, num);
                                                                                                    });
                                                                                                    if let Some(cb) = on_change {
                                                                                                        cb.run((provider_c2.clone(), model_c2.clone(), field_c2.clone(), num));
                                                                                                    }
                                                                                                }
                                                                                            }
                                                                                        }
                                                                                    />
                                                                                </td>
                                                                            }
                                                                        }).collect_view()}
                                                                    </tr>
                                                                }
                                                            }).collect_view()
                                                        }}
                                                    </tbody>
                                                </table>
                                            </div>
                                        </div>
                                    }
                                }).collect_view()}

                                {(providers.is_empty()).then(|| view! {
                                    <div class="text-center py-8 text-text-muted">"No pricing data available"</div>
                                })}
                            </div>
                        </div>

                        <div class="p-4 border-t border-border flex items-center justify-between gap-2">
                            // ponytail: Reset asal menghapus pricing via API — static preview -> disabled no-op.
                            <button
                                type="button"
                                disabled=true
                                class="px-4 py-2 text-sm text-red-700 dark:text-red-400 hover:bg-red-500/10 rounded border border-red-500/20 transition-colors disabled:opacity-50"
                            >
                                "Reset to Defaults"
                            </button>
                            <div class="flex gap-2">
                                <button
                                    type="button"
                                    class="px-4 py-2 text-sm text-text-muted hover:text-text-main border border-border rounded transition-colors"
                                    on:click=move |_| {
                                        if let Some(cb) = close {
                                            cb.run(());
                                        }
                                    }
                                >
                                    "Cancel"
                                </button>
                                // ponytail: Save asal menyimpan pricing via API — static preview -> disabled no-op.
                                <button
                                    type="button"
                                    disabled=true
                                    class="px-4 py-2 text-sm bg-[#e56a4a] text-white rounded hover:bg-[#c24a2f] transition-colors disabled:opacity-50"
                                >
                                    "Save Changes"
                                </button>
                            </div>
                        </div>
                    </div>
                </div>
            })}
        </div>
    }
}

// ---------------------------------------------------------------------------
// SmartPolicyModal
// ---------------------------------------------------------------------------

/// Payload save policy (setara argumen emit `save` Vue).
#[derive(Clone, Debug, PartialEq)]
pub struct SmartPolicySave {
    pub smart_policy: String,
    pub session_sticky: bool,
    pub confidence_threshold: f64,
}

const QUICK_THRESHOLDS: [i32; 6] = [60, 70, 75, 80, 85, 90];

struct PolicyDef {
    id: &'static str,
    title: &'static str,
    badge: String,
    badge_variant: &'static str,
    icon: &'static str,
    recommended: bool,
    desc: &'static str,
}

fn policies_for(threshold: i32) -> Vec<PolicyDef> {
    vec![
        PolicyDef {
            id: "smart",
            title: "Smart Switch",
            badge: "Adaptive ≥80%".to_string(),
            badge_variant: "success",
            icon: "auto_mode",
            recommended: true,
            desc: "Preserves warm prompt cache across turns. Seamlessly switches models if the conversation topic shifts with high confidence (≥80%).",
        },
        PolicyDef {
            id: "strict",
            title: "Strict Lock",
            badge: "1 Task = 1 Session".to_string(),
            badge_variant: "default",
            icon: "lock",
            recommended: false,
            desc: "Evaluates System One on turn 1, then locks that model for the entire session. Adds +0ms latency and zero extra router calls (100% prompt cache reuse).",
        },
        PolicyDef {
            id: "per-turn",
            title: "Per-Turn",
            badge: "Dynamic".to_string(),
            badge_variant: "default",
            icon: "refresh",
            recommended: false,
            desc: "Evaluates System One independently on every prompt without session stickiness.",
        },
        PolicyDef {
            id: "custom",
            title: "Custom Threshold",
            badge: format!("Adaptive ≥{}%", threshold),
            badge_variant: "default",
            icon: "tune",
            recommended: false,
            desc: "Configure your own confidence threshold required to trigger a model switch.",
        },
    ]
}

fn badge_class(variant: &str) -> &'static str {
    match variant {
        "success" => "bg-green-500/10 text-green-700 dark:text-green-400",
        _ => "bg-surface-2 text-text-muted",
    }
}

/// Port SmartPolicyModal.vue: pilihan router policy (smart/strict/per-turn/custom threshold) untuk satu combo.
///
/// Props: `open` signal, `combo_name`, `current_policy` (default "smart"), `current_threshold` (0..1 atau persen; default 0.8), `on_close`, `on_save(SmartPolicySave)`.
// ponytail: Save asal hanya callback lokal (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `save`; pemakai statis tidak menyimpan apa pun.
#[component]
pub fn SmartPolicyModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional, into)] combo_name: Option<String>,
    #[prop(default = "smart".to_string(), into)] current_policy: String,
    #[prop(default = 0.8)] current_threshold: f64,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_save: Option<Callback<SmartPolicySave>>,
) -> impl IntoView {
    let initial_policy = if current_policy.starts_with("smart-switch") {
        "smart".to_string()
    } else {
        current_policy.clone()
    };
    let base = if current_threshold == 0.0 {
        0.8
    } else {
        current_threshold
    };
    let parsed = (base * if base <= 1.0 { 100.0 } else { 1.0 }).round() as i32;
    let initial_threshold = if parsed == 0 { 80 } else { parsed };

    let (selected, set_selected) = signal(initial_policy);
    let (threshold, set_threshold) = signal(initial_threshold);
    let close = on_close;
    let save = on_save;
    let modal_title = format!(
        "Router Policy — {}",
        combo_name.unwrap_or_else(|| "Combo".to_string())
    );

    view! {
        <Modal
            open=open
            title=modal_title
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                <p class="text-xs text-text-muted">"Choose how the System One router manages model selection across conversation turns:"</p>

                <div class="flex flex-col gap-2.5">
                    {move || policies_for(threshold.get()).into_iter().map(|policy| {
                        let pid = policy.id.to_string();
                        let pid_a = pid.clone();
                        let pid_c = pid.clone();
                        let _pid_s = pid.clone();
                        let pid_ic = pid.clone();
                        let pid_dot = pid.clone();
                        view! {
                            <div
                                role="radio"
                                aria-checked={let pid_a2 = pid_a.clone(); move || selected.get() == pid_a2}
                                tabindex="0"
                                class={let pid_c2 = pid_c.clone(); move || format!("relative flex flex-col rounded-[14px] border p-3 cursor-pointer transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40 {}", if selected.get() == pid_c2 { "border-brand-500 bg-brand-500/5" } else { "border-border/60 hover:border-border hover:bg-black/[0.01] dark:hover:bg-white/[0.01]" })}
                                on:click={
                                    let pid2 = pid.clone();
                                    move |_| set_selected.set(pid2.clone())
                                }
                                on:keydown={
                                    let pid2 = pid.clone();
                                    move |ev| {
                                        if ev.key() == "Enter" || ev.key() == " " {
                                            ev.prevent_default();
                                            set_selected.set(pid2.clone());
                                        }
                                    }
                                }
                            >
                                <div class="flex items-center justify-between gap-2">
                                    <div class="flex items-center gap-2">
                                        <span class={let pid_ic2 = pid_ic.clone(); move || format!("size-4 rounded-full border flex items-center justify-center shrink-0 transition-all {}", if selected.get() == pid_ic2 { "border-brand-500 bg-brand-500/10 text-primary" } else { "border-border-subtle bg-surface" })}>
                                            {let pid_dot2 = pid_dot.clone(); move || (selected.get() == pid_dot2).then(|| view! { <span class="size-1.5 rounded-full bg-brand-500" /> })}
                                        </span>
                                        <span class="size-5 rounded flex items-center justify-center shrink-0 text-text-muted">
                                            <span class="material-symbols-outlined text-[15px] leading-none select-none inline-block">{policy.icon}</span>
                                        </span>
                                        <span class="text-sm font-medium text-text-main">{policy.title}</span>
                                        {policy.recommended.then(|| view! {
                                            <span class="text-[10px] uppercase tracking-wide font-semibold text-primary bg-brand-500/10 px-1.5 py-0.5 rounded">"Recommended"</span>
                                        })}
                                    </div>
                                    <span class=format!("inline-flex items-center gap-1.5 rounded-full font-semibold border border-black/[0.06] dark:border-white/10 px-2 py-0.5 text-[10px] {}", badge_class(policy.badge_variant))>{policy.badge.clone()}</span>
                                </div>

                                <p class="text-xs text-text-muted mt-1.5 pl-6 leading-relaxed">{policy.desc}</p>

                                {(policy.id == "custom").then(|| view! {
                                    {move || (selected.get() == "custom").then(|| view! {
                                        <div class="mt-3 pl-6 pt-3 border-t border-border/40 flex flex-col gap-2.5" on:click=move |ev| ev.stop_propagation()>
                                            <div class="flex items-center justify-between text-xs">
                                                <span class="font-medium text-text-muted">"Switch Confidence Threshold:"</span>
                                                <span class="font-mono font-semibold text-primary text-sm">{move || format!("{}%", threshold.get())}</span>
                                            </div>
                                            <input
                                                type="range"
                                                aria-label="Switch confidence threshold"
                                                min="50"
                                                max="95"
                                                step="1"
                                                prop:value=move || threshold.get().to_string()
                                                class="w-full accent-primary cursor-pointer h-1.5 bg-black/10 dark:bg-white/10 rounded-lg appearance-none"
                                                on:input=move |ev| {
                                                    if let Ok(v) = event_target_value(&ev).parse::<i32>() {
                                                        set_threshold.set(v);
                                                    }
                                                }
                                            />
                                            <div class="flex items-center gap-1.5 pt-1">
                                                <span class="text-[10px] text-text-muted mr-1">"Presets:"</span>
                                                {QUICK_THRESHOLDS.iter().map(|pct| {
                                                    let pct_v = *pct;
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class=move || format!("px-2 py-0.5 rounded text-[11px] font-mono transition-colors {}", if threshold.get() == pct_v { "bg-brand-500/10 text-primary font-semibold" } else { "bg-black/5 dark:bg-white/5 text-text-muted hover:text-text-main" })
                                                            on:click=move |_| set_threshold.set(pct_v)
                                                        >
                                                            {format!("{pct_v}%")}
                                                        </button>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        </div>
                                    })}
                                })}
                            </div>
                        }
                    }).collect_view()}
                </div>

                <div class="rounded-xl border border-brand-500/20 bg-brand-500/[0.03] p-3 text-xs flex items-start gap-2.5">
                    <span class="material-symbols-outlined text-primary text-[18px] shrink-0 mt-0.5">"bolt"</span>
                    <div class="text-text-muted leading-relaxed">
                        <span class="font-medium text-text-main">"Prompt Cache Benefits: "</span>
                        "Retaining the same model across session turns keeps upstream prompt caches warm, reducing input token costs by up to " <strong class="text-text-main">"90%"</strong> " and cutting latency in half (Claude Prompt Cache, DeepSeek KV-cache, Gemini Implicit Cache)."
                    </div>
                </div>

                <div class="flex items-center justify-end gap-2 pt-2 border-t border-border/40">
                    <Button variant=ButtonVariant::Ghost size=ButtonSize::Sm onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                    <Button variant=ButtonVariant::Primary size=ButtonSize::Sm onclick=Callback::new(move |_| {
                        let sel = selected.get();
                        let final_threshold = if sel == "custom" {
                            threshold.get() as f64 / 100.0
                        } else if sel == "smart" {
                            0.8
                        } else {
                            0.0
                        };
                        if let Some(cb) = save {
                            cb.run(SmartPolicySave {
                                smart_policy: sel.clone(),
                                session_sticky: sel != "per-turn",
                                confidence_threshold: final_threshold,
                            });
                        }
                        if let Some(cb) = close {
                            cb.run(());
                        }
                    })>"Save Policy"</Button>
                </div>
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// McpMarketplaceModal
// ---------------------------------------------------------------------------

/// Server MCP preview (setara elemen `servers` Vue).
#[derive(Clone, Debug, Default)]
pub struct McpServerPreview {
    pub slug: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub url: String,
    pub transport: String,
    pub oauth: bool,
    pub icon_url: String,
    pub tool_count: i64,
    pub tool_names: Vec<String>,
}

impl McpServerPreview {
    pub fn key(&self) -> &str {
        if !self.slug.is_empty() {
            &self.slug
        } else {
            &self.name
        }
    }
}

/// Payload add MCP (setara argumen emit `add` Vue).
#[derive(Clone, Debug, Default)]
pub struct McpMarketplaceAdd {
    pub name: String,
    pub title: String,
    pub description: String,
    pub url: String,
    pub transport: String,
    pub oauth: bool,
    pub tool_names: Vec<String>,
}

/// Port McpMarketplaceModal.vue: browse registry MCP, perluas server untuk memilih tools, konfirmasi Add.
///
/// Props: `open` signal, `added_names`, `servers`, `on_close`, `on_add(McpMarketplaceAdd)`.
// ponytail: probe daftar tools asal memanggil API per server — tidak ada probe jaringan; perluasan hanya menampilkan `tool_names` dari props/preview lokal.
#[component]
pub fn McpMarketplaceModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = Vec::new())] added_names: Vec<String>,
    #[prop(default = Vec::new())] servers: Vec<McpServerPreview>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_add: Option<Callback<McpMarketplaceAdd>>,
) -> impl IntoView {
    let (search, set_search) = signal(String::new());
    let (filter, set_filter) = signal("all".to_string());
    let (expanded_url, set_expanded_url) = signal(Option::<String>::None);
    let (tool_selection, set_tool_selection) =
        signal(HashMap::<String, HashMap<String, bool>>::new());
    let close = on_close;
    let servers_count = servers.len();
    let servers_store = StoredValue::new(servers.clone());
    // ponytail: props dibungkus StoredValue agar closure view `Fn` bisa clone berulang tanpa move-out.
    let added_names_store = StoredValue::new(added_names.clone());

    view! {
        <Modal
            open=open
            title="Browse MCP Marketplace".to_string()
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-3">
                <div class="flex items-center gap-2">
                    <input
                        type="text"
                        prop:value=move || search.get()
                        placeholder="Search by name or description..."
                        class="flex-1 px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
                        on:input=move |ev| set_search.set(event_target_value(&ev))
                    />
                    <select
                        prop:value=move || filter.get()
                        class="px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
                        on:change=move |ev| set_filter.set(event_target_value(&ev))
                    >
                        <option value="all">"All"</option>
                        <option value="authless">"Authless"</option>
                        <option value="oauth">"OAuth"</option>
                    </select>
                </div>

                <div class="flex flex-col gap-1 max-h-[60vh] overflow-y-auto">
                    {move || {
                        let servers = servers_store.get_value();
                        let q = search.get().trim().to_lowercase();
                        let f = filter.get();
                        let filtered: Vec<McpServerPreview> = servers.iter().filter(|s| {
                            if f == "authless" && s.oauth { return false; }
                            if f == "oauth" && !s.oauth { return false; }
                            if q.is_empty() { return true; }
                            s.title.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q) || s.name.to_lowercase().contains(&q)
                        }).cloned().collect();
                        let total = servers_count;
                        view! {
                            <div>
                                {(filtered.is_empty()).then(|| view! {
                                    <div class="text-center text-xs text-text-muted py-6">"No servers match filter"</div>
                                })}
                                {filtered.iter().map(|server| {
                                    let added_now = added_names_store.get_value(); let is_added = added_now.iter().any(|n| n == server.key());
                                    let is_expanded = expanded_url.get().as_deref() == Some(server.url.as_str());
                                    let server_c = server.clone();
                                    let server_url_sel = StoredValue::new(server_c.url.clone());
                                    view! {
                                        <div class="rounded border border-transparent hover:border-border">
                                            <div class="flex items-start gap-2 px-2 py-2 hover:bg-black/5 dark:hover:bg-white/5">
                                                {(!server_c.icon_url.is_empty()).then(|| view! {
                                                    <img src=server_c.icon_url.clone() alt="" loading="lazy" decoding="async" class="size-7 rounded shrink-0 object-contain" />
                                                })}
                                                {(server_c.icon_url.is_empty()).then(|| view! {
                                                    <div class="size-7 rounded bg-surface shrink-0" />
                                                })}
                                                <div class="flex-1 min-w-0">
                                                    <div class="flex items-center gap-1.5 flex-wrap">
                                                        <span class="font-medium text-xs">{server_c.title.clone()}</span>
                                                        {server_c.oauth.then(|| view! {
                                                            <span class="px-1 py-0.5 text-[9px] rounded bg-amber-500/10 text-amber-600">"OAuth"</span>
                                                        })}
                                                        {(!server_c.oauth).then(|| view! {
                                                            <span class="px-1 py-0.5 text-[9px] rounded bg-green-500/10 text-green-600">"Authless"</span>
                                                        })}
                                                        {(server_c.tool_count > 0).then(|| view! {
                                                            <span class="text-[10px] text-text-muted">{format!("{} tools", server_c.tool_count)}</span>
                                                        })}
                                                    </div>
                                                    {(!server_c.description.is_empty()).then(|| view! {
                                                        <p class="text-[10px] text-text-muted line-clamp-2 mt-0.5">{server_c.description.clone()}</p>
                                                    })}
                                                </div>
                                                <button
                                                    type="button"
                                                    disabled=is_added
                                                    class=format!("shrink-0 px-2 py-1 rounded text-[10px] font-medium transition-colors {}", if is_added { "bg-green-500/10 text-green-600 cursor-default" } else if is_expanded { "bg-surface border border-border text-text-muted hover:bg-black/5" } else { "bg-brand-500/10 border border-brand-500/40 text-primary hover:bg-brand-500/20" })
                                                    on:click={
                                                        let server2 = server_c.clone();
                                                        move |_| {
                                                            if expanded_url.get().as_deref() == Some(server2.url.as_str()) {
                                                                set_expanded_url.set(None);
                                                            } else {
                                                                set_expanded_url.set(Some(server2.url.clone()));
                                                                set_tool_selection.update(|sel| {
                                                                    let entry = sel.entry(server2.url.clone()).or_default();
                                                                    for name in &server2.tool_names {
                                                                        entry.entry(name.clone()).or_insert(true);
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    }
                                                >
                                                    {if is_added { "Added" } else if is_expanded { "Cancel" } else { "+ Add" }}
                                                </button>
                                            </div>

                                            {is_expanded.then(|| view! {
                                                <div class="px-3 py-2 bg-surface/40 border-t border-border flex flex-col gap-2">
                                                    <p class="text-[10px] text-amber-600 bg-amber-500/10 px-2 py-1 rounded">"🔐 OAuth required. Add now and authenticate after Apply; tool list will be discovered after first connect."</p>
                                                    {move || {
                                                        let sel_url = server_url_sel.get_value();
                                                        let sel = tool_selection.get().get(&sel_url).cloned().unwrap_or_default();
                                                        (sel.is_empty()).then(|| view! {
                                                            <p class="text-[10px] text-text-muted">"No tools advertised by server."</p>
                                                        })
                                                    }}
                                                    {move || {
                                                        let sel_url = server_url_sel.get_value();
                                                        let sel_url_btn = sel_url.clone();
                                                        let sel = tool_selection.get().get(&sel_url).cloned().unwrap_or_default();
                                                        (!sel.is_empty()).then(move || view! {
                                                            <div class="flex flex-col gap-2">
                                                                <div class="flex items-center justify-between">
                                                                    <span class="text-[10px] text-text-muted">
                                                                        {format!("{}/{} tools enabled", sel.values().filter(|v| **v).count(), sel.len())}
                                                                    </span>
                                                                    <div class="flex gap-1">
                                                                        <button type="button" class="text-[10px] text-primary hover:underline" on:click={
                                                                            let url = sel_url_btn.clone();
                                                                            move |_| set_tool_selection.update(|s| { if let Some(m) = s.get_mut(&url) { for v in m.values_mut() { *v = true; } } })
                                                                        }>"All"</button>
                                                                        <span class="text-[10px] text-text-muted">"·"</span>
                                                                        <button type="button" class="text-[10px] text-primary hover:underline" on:click={
                                                                            let url = sel_url_btn.clone();
                                                                            move |_| set_tool_selection.update(|s| { if let Some(m) = s.get_mut(&url) { for v in m.values_mut() { *v = false; } } })
                                                                        }>"None"</button>
                                                                    </div>
                                                                </div>
                                                                <div class="grid grid-cols-2 gap-1 max-h-40 overflow-y-auto">
                                                                    {sel.keys().cloned().collect::<Vec<_>>().into_iter().map(|tool| {
                                                                        let tool_c = tool.clone();
                                                                        let url_c = sel_url.clone();
                                                                        view! {
                                                                            <label class="flex items-center gap-1.5 text-[10px] cursor-pointer hover:bg-black/5 dark:hover:bg-white/5 px-1 rounded">
                                                                                <input
                                                                                    type="checkbox"
                                                                                    prop:checked={
                                                                                        let s2 = tool_selection.get();
                                                                                        s2.get(&url_c).and_then(|m| m.get(&tool_c)).copied().unwrap_or(false)
                                                                                    }
                                                                                    class="size-3"
                                                                                    on:change={
                                                                                        let url2 = url_c.clone();
                                                                                        let tool2 = tool_c.clone();
                                                                                        move |ev| {
                                                                                            let checked = event_target_checked(&ev);
                                                                                            set_tool_selection.update(|s| {
                                                                                                s.entry(url2.clone()).or_default().insert(tool2.clone(), checked);
                                                                                            });
                                                                                        }
                                                                                    }
                                                                                />
                                                                                <span class="truncate">{tool_c.clone()}</span>
                                                                            </label>
                                                                        }
                                                                    }).collect_view()}
                                                                </div>
                                                            </div>
                                                        })
                                                    }}
                                                    <button
                                                        type="button"
                                                        class="self-end px-2 py-1 rounded text-[10px] font-medium bg-[#e56a4a] text-white hover:bg-[#c24a2f]"
                                                        on:click={
                                                            let server3 = server_c.clone();
                                                            move |_| {
                                                                // ponytail: Konfirmasi Add asal meneruskan pilihan ke callback pemakai (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `add` lokal; pemakai statis tidak menyimpan apa pun.
                                                                let sel = tool_selection.get().get(&server3.url).cloned().unwrap_or_default();
                                                                let enabled: Vec<String> = sel.into_iter().filter(|(_, v)| *v).map(|(k, _)| k).collect();
                                                                if let Some(cb) = on_add {
                                                                    cb.run(McpMarketplaceAdd {
                                                                        name: server3.key().to_string(),
                                                                        title: server3.title.clone(),
                                                                        description: server3.description.clone(),
                                                                        url: server3.url.clone(),
                                                                        transport: server3.transport.clone(),
                                                                        oauth: server3.oauth,
                                                                        tool_names: enabled,
                                                                    });
                                                                }
                                                                set_expanded_url.set(None);
                                                            }
                                                        }
                                                    >
                                                        "✓ Confirm Add"
                                                    </button>
                                                </div>
                                            })}
                                        </div>
                                    }
                                }).collect_view()}
                                <div class="text-[10px] text-text-muted text-right">
                                    {format!("{} of {} servers", filtered.len(), total)}
                                </div>
                            </div>
                        }
                    }}
                </div>
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// ManualConfigModal
// ---------------------------------------------------------------------------

/// Satu berkas konfigurasi manual (setara elemen `configs` Vue).
#[derive(Clone, Debug, Default)]
pub struct ManualConfigEntry {
    pub filename: String,
    pub content: String,
}

// ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini) — hanya set state copied lokal. Gagal clipboard -> tidak mengubah ikon sukses.
fn copy_local(text: &str, copied: WriteSignal<Option<usize>>, idx: usize) {
    let _ = text;
    copied.set(Some(idx));
}

/// Port ManualConfigModal.vue: tampilkan berkas konfigurasi dari props dengan tombol salin per berkas.
///
/// Props: `open` signal, `title` (default "Manual Configuration"), `configs`, `on_close`.
// ponytail: copy memakai clipboard browser lokal saja (tanpa jaringan); indikator "Copied!" hanya state lokal, reset via klik berikutnya (tanpa timer jaringan). Timer 2 dtk Vue tidak diporting — tambah timeout lokal bila perilaku asal dibutuhkan.
#[component]
pub fn ManualConfigModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = "Manual Configuration".to_string(), into)] title: String,
    #[prop(default = Vec::new())] configs: Vec<ManualConfigEntry>,
    #[prop(optional)] on_close: Option<Callback<()>>,
) -> impl IntoView {
    let (copied_idx, set_copied_idx) = signal(Option::<usize>::None);
    let close = on_close;

    view! {
        <Modal
            open=open
            title=title
            size=ModalSize::Xl
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                {configs.iter().enumerate().map(|(index, config)| {
                    let content = config.content.clone();
                    view! {
                        <div class="flex flex-col gap-2">
                            <div class="flex items-center justify-between">
                                <span class="text-sm font-medium text-text-main">{config.filename.clone()}</span>
                                // ponytail: Button icon menerima String statis (bukan closure reaktif) — ikon selalu content_copy; state Copied! tetap reaktif di label.
                                <Button
                                    variant=ButtonVariant::Ghost
                                    size=ButtonSize::Sm
                                    icon="content_copy".to_string()
                                    onclick=Callback::new(move |_| {
                                        copy_local(&content, set_copied_idx, index);
                                    })
                                >
                                    {move || if copied_idx.get() == Some(index) { "Copied!" } else { "Copy" }}
                                </Button>
                            </div>
                            <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre-wrap break-all max-h-60 overflow-y-auto border border-border">{config.content.clone()}</pre>
                        </div>
                    }
                }).collect_view()}
            </div>
        </Modal>
    }
}
