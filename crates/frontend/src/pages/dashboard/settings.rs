//! Port statis dari `settings/pricing/page.vue` (halaman pricing).
//!
//! ponytail: data pricing kini dari GET /api/pricing nyata dengan fallback preview lokal; tidak ada halaman `settings/page.vue` di repo Vue — router memetakan
//! `/dashboard/settings` ke halaman pricing yang sama. `SettingsPage` di sini alias visual ke `PricingPage`.

use leptos::prelude::*;

use super::{Btn, BtnVariant, Card, Modal, ModalSize, Pad};

#[derive(Clone)]
struct PricingEntry {
    provider: String,
    model: String,
    rates: [f64; 5],
}

// ponytail: fallback persis bila GET /api/pricing gagal atau bukan object.
const PREVIEW_PRICING: &[(&str, &str, [f64; 5])] = &[
    ("ce", "deepseek-v4-flash", [0.14, 0.28, 0.014, 0.28, 0.175]),
    ("ce", "qwen3-coder", [0.5, 2.0, 0.05, 2.0, 0.625]),
    ("openai", "gpt-5", [1.25, 10.0, 0.125, 10.0, 1.5625]),
    ("anthropic", "claude-sonnet-4-5", [3.0, 15.0, 0.3, 15.0, 3.75]),
    ("gemini", "gemini-2.5-pro", [1.25, 10.0, 0.315, 10.0, 1.5625]),
    ("xai", "grok-4", [3.0, 15.0, 0.75, 15.0, 3.75]),
    ("openrouter", "auto", [1.0, 3.0, 0.1, 3.0, 1.25]),
];

fn preview_pricing() -> Vec<PricingEntry> {
    let mut entries: Vec<PricingEntry> = PREVIEW_PRICING
        .iter()
        .map(|(provider, model, rates)| PricingEntry {
            provider: provider.to_string(),
            model: model.to_string(),
            rates: *rates,
        })
        .collect();
    entries.sort_by(|a, b| a.provider.cmp(&b.provider).then_with(|| a.model.cmp(&b.model)));
    entries
}

fn rate_at(v: &serde_json::Value, field: &str) -> f64 {
    v.get(field).and_then(serde_json::Value::as_f64).unwrap_or(0.0)
}

// ponytail: flatten {provider:{model:{input,output,cached,reasoning,cache_creation}}} disortir provider lalu model.
fn pricing_from_json(v: &serde_json::Value) -> Option<Vec<PricingEntry>> {
    let providers = v.as_object()?;
    let mut entries = Vec::new();
    for (provider, models) in providers {
        let models = models.as_object()?;
        for (model, rates) in models {
            entries.push(PricingEntry {
                provider: provider.clone(),
                model: model.clone(),
                rates: [
                    rate_at(rates, FIELDS[0]),
                    rate_at(rates, FIELDS[1]),
                    rate_at(rates, FIELDS[2]),
                    rate_at(rates, FIELDS[3]),
                    rate_at(rates, FIELDS[4]),
                ],
            });
        }
    }
    entries.sort_by(|a, b| a.provider.cmp(&b.provider).then_with(|| a.model.cmp(&b.model)));
    Some(entries)
}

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
    // ponytail: preview tampil selama loading; diganti GET /api/pricing bila sukses berupa object.
    let (editing, set_editing) = signal(preview_pricing());
    let pricing_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if pricing_fired.get_untracked() {
            return;
        }
        pricing_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/pricing").await {
                if let Some(entries) = pricing_from_json(&v) {
                    set_editing.set(entries);
                }
            }
        });
    });
    let saving = RwSignal::new(false);
    let resetting = RwSignal::new(false);

    let on_input = move |provider: String, model: String, field_idx: usize, raw: String| {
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

    let handle_save = Callback::new(move |_| {
        if saving.get_untracked() || resetting.get_untracked() {
            return;
        }
        saving.set(true);
        let mut payload = serde_json::Map::new();
        for entry in editing.get_untracked() {
            let provider_entry = payload
                .entry(entry.provider)
                .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            if let serde_json::Value::Object(provider_models) = provider_entry {
                provider_models.insert(
                    entry.model,
                    serde_json::json!({
                        "input": entry.rates[0],
                        "output": entry.rates[1],
                        "cached": entry.rates[2],
                        "reasoning": entry.rates[3],
                        "cache_creation": entry.rates[4],
                    }),
                );
            }
        }
        let body = serde_json::Value::Object(payload);
        leptos::task::spawn_local(async move {
            let result = crate::api::put_json("/api/pricing", &body).await;
            saving.set(false);
            if result.is_ok() {
                set_show_modal.set(false);
            }
        });
    });

    let handle_reset = Callback::new(move |_| {
        if saving.get_untracked() || resetting.get_untracked() {
            return;
        }
        resetting.set(true);
        leptos::task::spawn_local(async move {
            let result = crate::api::post_json("/api/pricing/reset-all", &serde_json::json!({})).await;
            if result.is_ok() {
                if let Ok(v) = crate::api::get_json("/api/pricing").await {
                    if let Some(entries) = pricing_from_json(&v) {
                        set_editing.set(entries);
                    }
                }
            }
            resetting.set(false);
        });
    });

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
                    <div class="text-2xl font-bold mt-1 tabular-nums">{move || editing.get().len()}</div>
                </Card>
                <Card pad=Pad::Sm>
                    <div class="text-text-muted text-sm uppercase font-semibold">"Providers"</div>
                    <div class="text-2xl font-bold mt-1 tabular-nums">{move || {
                        let mut p: Vec<String> = editing.get().iter().map(|e| e.provider.clone()).collect();
                        p.sort();
                        p.dedup();
                        p.len()
                    }}</div>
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
                    {move || {
                        let entries = editing.get();
                        let mut provider_names: Vec<String> = entries.iter().map(|e| e.provider.clone()).collect();
                        provider_names.sort();
                        provider_names.dedup();
                        let extra_count = provider_names.len().saturating_sub(5);
                        let mut preview: Vec<leptos::tachys::view::any_view::AnyView> = provider_names.iter().take(5).map(|p| {
                            let count = entries.iter().filter(|e| &e.provider == p).count();
                            let label = p.to_uppercase();
                            view! {
                                <div class="text-sm">
                                    <span class="font-semibold">{format!("{}:", label)}</span>
                                    <span class="text-text-muted">{format!(" {} models", count)}</span>
                                </div>
                            }.into_any()
                        }).collect();
                        if extra_count > 0 {
                            preview.push(view! { <div class="text-sm text-text-muted">{format!("+ {} more providers", extra_count)}</div> }.into_any());
                        }
                        preview
                    }}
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
                    {move || {
                        let entries = editing.get();
                        let mut provider_names: Vec<String> = entries.iter().map(|e| e.provider.clone()).collect();
                        provider_names.sort();
                        provider_names.dedup();
                        if provider_names.is_empty() {
                            return vec![view! { <div class="text-center py-8 text-text-muted">"No pricing data available"</div> }.into_any()];
                        }
                        provider_names.iter().map(|provider| {
                            let provider_label = provider.to_uppercase();
                            let rows: Vec<PricingEntry> = entries.iter().filter(|e| &e.provider == provider).cloned().collect();
                            let cells = rows.iter().map(|entry| {
                                let model = entry.model.clone();
                                let prov_owned = entry.provider.clone();
                                let model_owned = entry.model.clone();
                                let field_inputs = FIELDS.iter().enumerate().map(|(fi, field)| {
                                    let val = entry.rates[fi];
                                    let provider_for_input = prov_owned.clone();
                                    let model_for_input = model_owned.clone();
                                    let aria = format!("{} {} rate", model_owned, field);
                                    view! {
                                        <td class="px-3 py-2">
                                            <input
                                                type="number"
                                                step="0.01"
                                                min="0"
                                                aria-label=aria
                                                prop:value=move || {
                                                    let cur2 = editing.get();
                                                    let v = cur2.iter().find(|e| e.provider == provider_for_input && e.model == model_for_input).map(|e| e.rates[fi]).unwrap_or(val);
                                                    fmt_rate(v)
                                                }
                                                class="w-20 px-2 py-1 text-right bg-surface border border-border rounded focus:outline-none focus:border-primary"
                                                on:input={
                                                    let prov: String = prov_owned.clone();
                                                    let model: String = model_owned.clone();
                                                    move |ev| on_input(prov.clone(), model.clone(), fi, event_target_value(&ev))
                                                }
                                            />
                                        </td>
                                    }.into_any()
                                }).collect_view();
                                view! {
                                    <tr class="hover:bg-surface-2/50">
                                        <td class="px-3 py-2 font-medium">{model.clone()}</td>
                                        {field_inputs}
                                    </tr>
                                }.into_any()
                            }).collect_view();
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
                            }.into_any()
                        }).collect::<Vec<leptos::tachys::view::any_view::AnyView>>()
                    }}
                </div>
                <div class="flex items-center justify-end gap-2 pt-4">
                    <button type="button" class="px-4 py-2 text-sm text-red-700 dark:text-red-400 hover:bg-red-500/10 rounded border border-red-500/20 transition-colors" on:click=move |_| handle_reset.run(())>"Reset to Defaults"</button>
                    <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_modal.set(false))>"Cancel"</Btn>
                    <button type="button" class="px-4 py-2 text-sm bg-[#e56a4a] text-white rounded hover:bg-[#c24a2f] transition-colors" on:click=move |_| handle_save.run(())>"Save Changes"</button>
                </div>
            </Modal>
        </div>
    }
}
