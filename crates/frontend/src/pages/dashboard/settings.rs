//! Port statis dari `settings/pricing/page.vue` (halaman pricing).
//!
//! ponytail: tidak ada halaman `settings/page.vue` di repo Vue — router memetakan
//! `/dashboard/settings` ke halaman pricing yang sama. `SettingsPage` di sini
//! alias visual ke `PricingPage`. Data pricing dari konstanta `previewPricing`
//! lokal; edit angka di modal hanya state lokal, Save/Reset no-op (Vue asal juga
//! menutup modal tanpa fetch pada Save, Reset kosong). Tidak ada fetch/polling.

use leptos::prelude::*;

use super::{Btn, BtnVariant, Card, Modal, ModalSize, Pad};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
#[derive(Clone, Copy)]
struct Rate {
    input: f64,
    output: f64,
    cached: f64,
    reasoning: f64,
    cache_creation: f64,
}

#[derive(Clone)]
struct PricingEntry {
    provider: &'static str,
    model: &'static str,
    rates: [f64; 5],
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_PRICING: &[PricingEntry] = &[
    PricingEntry { provider: "ce", model: "deepseek-v4-flash", rates: [0.14, 0.28, 0.014, 0.28, 0.175] },
    PricingEntry { provider: "ce", model: "qwen3-coder", rates: [0.5, 2.0, 0.05, 2.0, 0.625] },
    PricingEntry { provider: "openai", model: "gpt-5", rates: [1.25, 10.0, 0.125, 10.0, 1.5625] },
    PricingEntry { provider: "anthropic", model: "claude-sonnet-4-5", rates: [3.0, 15.0, 0.3, 15.0, 3.75] },
    PricingEntry { provider: "gemini", model: "gemini-2.5-pro", rates: [1.25, 10.0, 0.315, 10.0, 1.5625] },
    PricingEntry { provider: "xai", model: "grok-4", rates: [3.0, 15.0, 0.75, 15.0, 3.75] },
    PricingEntry { provider: "openrouter", model: "auto", rates: [1.0, 3.0, 0.1, 3.0, 1.25] },
];

const FIELDS: [&str; 5] = ["input", "output", "cached", "reasoning", "cache_creation"];

fn fmt_rate(v: f64) -> String {
    if v == v.trunc() {
        format!("{v:.2}")
    } else {
        format!("{v}")
    }
}

/// Halaman settings asal adalah halaman pricing (router `/dashboard/settings`
/// -> `settings/pricing/page.vue`). Komponen ini alias visual `PricingPage`.
#[component]
pub fn SettingsPage() -> impl IntoView {
    view! { <PricingPage /> }
}

#[component]
pub fn PricingPage() -> impl IntoView {
    let (show_modal, set_show_modal) = signal(false);
    // ponytail: editingPricing hanya state lokal modal; Save/Reset tidak memanggil API.
    let (editing, set_editing) = signal(PREVIEW_PRICING.to_vec());

    let providers: Vec<&str> = {
        let mut p: Vec<&str> = PREVIEW_PRICING.iter().map(|e| e.provider).collect();
        p.sort();
        p.dedup();
        p
    };
    let model_count = PREVIEW_PRICING.len();
    let provider_count = providers.len();
    let preview_providers: Vec<&str> = providers.iter().take(5).copied().collect();
    let extra_count = provider_count.saturating_sub(5);

    let on_input = move |provider: &'static str, model: &'static str, field_idx: usize, raw: String| {
        if let Ok(v) = raw.parse::<f64>() {
            if v >= 0.0 {
                set_editing.update(|entries| {
                    for e in entries.iter_mut() {
                        if e.provider == provider && e.model == model {
                            e.rates[field_idx] = v;
                        }
                    }
                });
            }
        }
    };

    view! {
        <div class="max-w-5xl mx-auto space-y-6">
            <div class="flex items-center justify-between gap-4">
                <div>
                    <h2 class="text-2xl font-semibold tracking-tight">"Pricing Settings"</h2>
                    <p class="text-text-muted mt-1">"Configure pricing rates for cost tracking and calculations"</p>
                </div>
                <Btn icon="edit".to_string() on_click=Callback::new(move |_| set_show_modal.set(true))>"Edit Pricing"</Btn>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-3 gap-4">
                <Card pad=Pad::Sm>
                    <div class="text-text-muted text-sm uppercase font-semibold">"Total Models"</div>
                    <div class="text-2xl font-bold mt-1 tabular-nums">{model_count}</div>
                </Card>
                <Card pad=Pad::Sm>
                    <div class="text-text-muted text-sm uppercase font-semibold">"Providers"</div>
                    <div class="text-2xl font-bold mt-1 tabular-nums">{provider_count}</div>
                </Card>
                <Card pad=Pad::Sm>
                    <div class="text-text-muted text-sm uppercase font-semibold">"Status"</div>
                    <div class="text-2xl font-bold mt-1 text-success">"Active"</div>
                </Card>
            </div>

            <Card pad=Pad::Md>
                <h2 class="text-xl font-semibold mb-4">"How Pricing Works"</h2>
                <div class="space-y-3 text-sm text-text-muted">
                    <p>
                        <strong>"Cost Calculation:"</strong>
                        " Costs are calculated based on token usage and pricing rates. Each request's cost is determined by: (input_tokens × input_rate) + (output_tokens × output_rate) + (cached_tokens × cached_rate)"
                    </p>
                    <p>
                        <strong>"Pricing Format:"</strong>
                        " All rates are in "
                        <strong>"dollars per million tokens"</strong>
                        " ($/1M tokens). Example: An input rate of 2.50 means $2.50 per 1,000,000 input tokens."
                    </p>
                    <p><strong>"Token Types:"</strong></p>
                    <ul class="list-disc list-inside ml-4 space-y-1">
                        <li><strong>"Input:"</strong>" Standard prompt tokens"</li>
                        <li><strong>"Output:"</strong>" Completion/response tokens"</li>
                        <li><strong>"Cached:"</strong>" Cached input tokens (typically 50% of input rate)"</li>
                        <li><strong>"Reasoning:"</strong>" Special reasoning/thinking tokens (fallback to output rate)"</li>
                        <li><strong>"Cache Creation:"</strong>" Tokens used to create cache entries (fallback to input rate)"</li>
                    </ul>
                    <p>
                        <strong>"Custom Pricing:"</strong>
                        " You can override default pricing for specific models. Reset to defaults anytime to restore standard rates."
                    </p>
                </div>
            </Card>

            <Card pad=Pad::Md>
                <div class="flex items-center justify-between mb-4">
                    <h2 class="text-xl font-semibold">"Current Pricing Overview"</h2>
                    <button type="button" class="text-primary hover:underline text-sm" on:click=move |_| set_show_modal.set(true)>"View Full Details"</button>
                </div>
                <div class="space-y-3">
                    {preview_providers.iter().map(|p| {
                        let count = PREVIEW_PRICING.iter().filter(|e| e.provider == *p).count();
                        let label = p.to_uppercase();
                        view! {
                            <div class="text-sm">
                                <span class="font-semibold">{format!("{}:", label)}</span>
                                <span class="text-text-muted">{format!(" {} models", count)}</span>
                            </div>
                        }
                    }).collect_view()}
                    {if extra_count > 0 {
                        Some(view! { <div class="text-sm text-text-muted">{format!("+ {} more providers", extra_count)}</div> })
                    } else { None }}
                </div>
            </Card>

            <Modal open=show_modal title="Pricing Configuration".to_string() size=ModalSize::Xl on_close=Callback::new(move |_| set_show_modal.set(false))>
                <div class="space-y-6">
                    <div class="bg-surface-2 border border-border rounded-lg p-3 text-sm">
                        <p class="font-medium mb-1">"Pricing Rates Format"</p>
                        <p class="text-text-muted">
                            "All rates are in "
                            <strong>"dollars per million tokens"</strong>
                            " ($/1M tokens). Example: Input rate of 2.50 means $2.50 per 1,000,000 input tokens."
                        </p>
                    </div>
                    {providers.iter().map(|provider| {
                        let provider_label = provider.to_uppercase();
                        let rows: Vec<PricingEntry> = PREVIEW_PRICING.iter().filter(|e| e.provider == *provider).cloned().collect();
                        let cells = move || {
                            let cur = editing.get();
                            rows.iter().map(|entry| {
                                let model = entry.model;
                                let prov_static: &'static str = entry.provider;
                                let model_static: &'static str = entry.model;
                                let field_inputs = FIELDS.iter().enumerate().map(|(fi, field)| {
                                    let val = cur.iter().find(|e| e.provider == prov_static && e.model == model_static).map(|e| e.rates[fi]).unwrap_or(0.0);
                                    let aria = format!("{} {} rate", model, field);
                                    view! {
                                        <td class="px-3 py-2">
                                            <input
                                                type="number"
                                                step="0.01"
                                                min="0"
                                                aria-label=aria
                                                prop:value=move || {
                                                    let cur2 = editing.get();
                                                    let v = cur2.iter().find(|e| e.provider == prov_static && e.model == model_static).map(|e| e.rates[fi]).unwrap_or(val);
                                                    fmt_rate(v)
                                                }
                                                class="w-20 px-2 py-1 text-right bg-surface border border-border rounded focus:outline-none focus:border-primary"
                                                on:input={
                                                    let prov: &'static str = prov_static;
                                                    move |ev| on_input(prov, model, fi, event_target_value(&ev))
                                                }
                                            />
                                        </td>
                                    }
                                }).collect_view();
                                view! {
                                    <tr class="hover:bg-surface-2/50">
                                        <td class="px-3 py-2 font-medium">{model}</td>
                                        {field_inputs}
                                    </tr>
                                }
                            }).collect_view()
                        };
                        view! {
                            <div class="border border-border rounded-lg overflow-hidden">
                                <div class="bg-surface-2 px-4 py-2 font-semibold text-sm">{provider_label}</div>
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
                                        <tbody class="divide-y divide-border">{cells}</tbody>
                                    </table>
                                </div>
                            </div>
                        }
                    }).collect_view()}
                    {if providers.is_empty() {
                        Some(view! { <div class="text-center py-8 text-text-muted">"No pricing data available"</div> })
                    } else { None }}
                </div>
                <div class="flex items-center justify-end gap-2 pt-4">
                    <button type="button" class="px-4 py-2 text-sm text-red-700 dark:text-red-400 hover:bg-red-500/10 rounded border border-red-500/20 transition-colors">"Reset to Defaults"</button>
                    <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_modal.set(false))>"Cancel"</Btn>
                    <button type="button" class="px-4 py-2 text-sm bg-[#e56a4a] text-white rounded hover:bg-[#c24a2f] transition-colors" on:click=move |_| set_show_modal.set(false)>"Save Changes"</button>
                </div>
            </Modal>
        </div>
    }
}
