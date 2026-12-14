//! Port statis 1:1 dari `combos/page.vue`.
//!
//! ponytail: create/edit/delete kini nyata via /api/combos; bulk delete nyata sekuensial, strategy/capacity tetap lokal. Model picker lokal dipertahankan
//! (katalog penuh buildModelGroups berbeda dari 9 model preview); SmartPolicyModal
//! digabung lokal setara. Drag dnd-kit asal diganti tombol move up/down yang
//! sudah ada di asal (handle visual dipertahankan).

use leptos::prelude::*;

use super::{
    caps_badges, fmt_compact, Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, ConfirmModal,
    Modal, ModalSize, Pad, SelectInput, TextInput, ToggleBtn,
};

const VALID_NAME: &[char] = &[
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L',
    'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '0', '1', '2', '3', '4',
    '5', '6', '7', '8', '9', '_', '.', '-',
];

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().all(|c| VALID_NAME.contains(&c))
}

const DEFAULT_FALLBACK: &str = "oc/mimo-v2.6-flash-free";
const STRATEGIES: &[(&str, &str)] = &[
    ("fallback", "Fallback — try in order"),
    ("round-robin", "Round Robin — rotate"),
    ("smart", "Smart Router — System One"),
    ("fusion", "Fusion — panel + judge"),
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_MODELS: &[(&str, &str)] = &[
    ("cc/claude-sonnet-4-5", "claude-sonnet-4-5"),
    ("cc/claude-opus-4-5", "claude-opus-4-5"),
    ("cc/claude-haiku-4-5", "claude-haiku-4-5"),
    ("cx/gpt-5", "gpt-5"),
    ("cx/gpt-5-mini", "gpt-5-mini"),
    ("gm/gemini-2.5-pro", "gemini-2.5-pro"),
    ("gm/gemini-2.5-flash", "gemini-2.5-flash"),
    ("oc/mimo-v2.6-flash-free", "mimo-v2.6-flash-free"),
    ("oc/jev-1.13-free", "jev-1.13-free"),
];
#[derive(Clone, Copy)]
struct Caps {
    vision: bool,
    reasoning: bool,
    context_window: i64,
    max_output: i64,
}
const DEFAULT_CAPS: Caps = Caps {
    vision: false,
    reasoning: false,
    context_window: 128000,
    max_output: 4096,
};
fn get_caps(full: &str) -> Caps {
    if full.is_empty() {
        return DEFAULT_CAPS;
    }
    let table: &[(&str, Caps)] = &[
        (
            "cc/claude-sonnet-4-5",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 200000,
                max_output: 8192,
            },
        ),
        (
            "cc/claude-opus-4-5",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 200000,
                max_output: 32000,
            },
        ),
        (
            "cc/claude-haiku-4-5",
            Caps {
                vision: true,
                reasoning: false,
                context_window: 200000,
                max_output: 8192,
            },
        ),
        (
            "cx/gpt-5",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 400000,
                max_output: 128000,
            },
        ),
        (
            "cx/gpt-5-mini",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 400000,
                max_output: 16384,
            },
        ),
        (
            "gm/gemini-2.5-pro",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 1048576,
                max_output: 65536,
            },
        ),
        (
            "gm/gemini-2.5-flash",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 1048576,
                max_output: 8192,
            },
        ),
        (
            "oc/mimo-v2.6-flash-free",
            Caps {
                vision: true,
                reasoning: true,
                context_window: 262144,
                max_output: 8192,
            },
        ),
        (
            "oc/jev-1.13-free",
            Caps {
                vision: false,
                reasoning: true,
                context_window: 128000,
                max_output: 4096,
            },
        ),
    ];
    if let Some((_, c)) = table.iter().find(|(k, _)| *k == full) {
        return *c;
    }
    let bare = full.rsplit('/').next().unwrap_or(full);
    table
        .iter()
        .find(|(k, _)| k.rsplit('/').next().unwrap_or(*k) == bare)
        .map(|(_, c)| *c)
        .unwrap_or(DEFAULT_CAPS)
}

fn fmt_k(n: i64) -> String {
    if n == 0 {
        return "?".to_string();
    }
    if n >= 1_000_000 {
        let m = n as f64 / 1_000_000.0;
        if m.fract() == 0.0 {
            format!("{}M", m as i64)
        } else {
            format!("{m:.1}M")
        }
    } else {
        format!("{}k", (n as f64 / 1000.0).round() as i64)
    }
}

fn resolve_provider(prefix: &str) -> &'static str {
    match prefix {
        "oc" => "opencode",
        "cc" => "anthropic",
        "cx" => "openai",
        "gm" => "gemini",
        _ => "opencode",
    }
}

#[derive(Clone)]
struct Combo {
    id: String,
    name: String,
    models: Vec<String>,
}

fn api_error_message(e: &crate::api::ApiError) -> String {
    match e {
        crate::api::ApiError::Network(_) => "Tidak dapat terhubung ke server.".to_string(),
        crate::api::ApiError::Status(_, body) => serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.to_string())
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Permintaan gagal. Silakan coba lagi.".to_string()),
        _ => e.to_string(),
    }
}

fn combo_from_api(v: &serde_json::Value) -> Option<Combo> {
    let obj = v.as_object()?;
    let id = obj.get("id").and_then(serde_json::Value::as_str)?;
    Some(Combo {
        id: id.to_string(),
        name: obj["name"].as_str().unwrap_or("").to_string(),
        models: obj["models"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

#[derive(Clone, Default)]
struct Strategy {
    fallback: String,
    router_model: String,
    judge_model: String,
    smart_policy: String,
    session_sticky: Option<bool>,
    threshold: f64,
}

fn policy_label(s: &Strategy) -> String {
    let policy = if !s.smart_policy.is_empty() {
        s.smart_policy.as_str()
    } else if s.session_sticky == Some(false) {
        "per-turn"
    } else {
        "smart"
    };
    match policy {
        "strict" => "Strict Lock".to_string(),
        "per-turn" => "Per-Turn".to_string(),
        "custom" => {
            let raw = s.threshold;
            let pct = if raw == 0.0 {
                80
            } else if raw <= 1.1 {
                (raw * 100.0).round() as i64
            } else {
                raw.round() as i64
            };
            format!("Custom (≥{}%)", if pct == 0 { 80 } else { pct })
        }
        _ => "Smart (≥80%)".to_string(),
    }
}

#[derive(Clone)]
struct CapEntry {
    enabled: bool,
    round_robin: bool,
    models: Vec<String>,
}
impl Default for CapEntry {
    fn default() -> Self {
        Self {
            enabled: true,
            round_robin: false,
            models: Vec::new(),
        }
    }
}

#[component]
pub fn CombosPage() -> impl IntoView {
    let combos_data: Vec<Combo> = vec![
        Combo {
            id: "combo-1".into(),
            name: "best-coding-combo".into(),
            models: vec![
                "cc/claude-sonnet-4-5".into(),
                "cx/gpt-5".into(),
                "gm/gemini-2.5-pro".into(),
                "oc/mimo-v2.6-flash-free".into(),
            ],
        },
        Combo {
            id: "combo-2".into(),
            name: "fast-combo".into(),
            models: vec![
                "oc/mimo-v2.6-flash-free".into(),
                "cc/claude-haiku-4-5".into(),
            ],
        },
        Combo {
            id: "combo-3".into(),
            name: "smart-combo".into(),
            models: vec!["cc/claude-sonnet-4-5".into(), "cx/gpt-5".into()],
        },
        Combo {
            id: "combo-4".into(),
            name: "fusion-combo".into(),
            models: vec![
                "cc/claude-sonnet-4-5".into(),
                "cx/gpt-5".into(),
                "gm/gemini-2.5-pro".into(),
            ],
        },
    ];
    let (combos, set_combos) = signal(combos_data);
    let refetch_combos = move || {
        let set_combos = set_combos;
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) = crate::api::get_json("/api/combos").await {
                set_combos.set(items.iter().filter_map(combo_from_api).collect());
            }
        });
    };
    let refetch_combos = StoredValue::new(refetch_combos);
    // ponytail: preview lokal tampil selama loading; diganti GET /api/combos bila sukses array.
    let combos_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if combos_fired.get_untracked() {
            return;
        }
        combos_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(serde_json::Value::Array(items)) =
                crate::api::get_json("/api/combos").await
            {
                set_combos.set(items.iter().filter_map(combo_from_api).collect());
            }
        });
    });

    let (search_query, set_search_query) = signal(String::new());
    let (selected_ids, set_selected_ids) = signal(Vec::<String>::new());
    let mut strategies_init: std::collections::HashMap<String, Strategy> =
        std::collections::HashMap::new();
    strategies_init.insert(
        "smart-combo".into(),
        Strategy {
            fallback: "smart".into(),
            smart_policy: "smart".into(),
            threshold: 0.8,
            ..Default::default()
        },
    );
    strategies_init.insert(
        "fusion-combo".into(),
        Strategy {
            fallback: "fusion".into(),
            ..Default::default()
        },
    );
    let (strategies, set_strategies) = signal(strategies_init);
    let (bulk_busy, set_bulk_busy) = signal(false);
    let saving = RwSignal::new(false);
    let deleting = RwSignal::new(false);
    let (show_create, set_show_create) = signal(false);
    let (editing_id, set_editing_id) = signal(String::new());
    let (form_name, set_form_name) = signal(String::new());
    let (form_models, set_form_models) = signal(Vec::<String>::new());
    let (name_error, set_name_error) = signal(String::new());
    let (edit_idx, set_edit_idx) = signal(-1i64);
    let (edit_draft, set_edit_draft) = signal(String::new());
    let (page_error, set_page_error) = signal(String::new());
    let (delete_id, set_delete_id) = signal(String::new());
    let (confirm_msg, set_confirm_msg) = signal(String::new());
    let (confirm_title, set_confirm_title) = signal("Confirm".to_string());
    let (confirm_text, set_confirm_text) = signal("Confirm".to_string());
    let (picker_open, set_picker_open) = signal(false);
    let (picker_ctx, set_picker_ctx) = signal(String::new());
    let (picker_title, set_picker_title) = signal(String::new());
    let (picker_search, set_picker_search) = signal(String::new());
    let (picker_combo_id, set_picker_combo_id) = signal(String::new());
    let (policy_open, set_policy_open) = signal(false);
    let (policy_combo, set_policy_combo) = signal(String::new());
    let (policy_sel, set_policy_sel) = signal("smart".to_string());
    let (policy_thresh, set_policy_thresh) = signal(80i64);
    let (copied_id, set_copied_id) = signal(String::new());
    let mut caps_init: std::collections::HashMap<String, CapEntry> =
        std::collections::HashMap::new();
    caps_init.insert(
        "vision".into(),
        CapEntry {
            enabled: true,
            round_robin: false,
            models: vec![DEFAULT_FALLBACK.into()],
        },
    );
    caps_init.insert("pdf".into(), CapEntry::default());
    caps_init.insert(
        "audioInput".into(),
        CapEntry {
            enabled: true,
            round_robin: false,
            models: Vec::new(),
        },
    );
    caps_init.insert("videoInput".into(), CapEntry::default());
    let (cap_adapter, set_cap_adapter) = signal(caps_init);

    let strategy_of =
        move |name: &str| -> Strategy { strategies.get().get(name).cloned().unwrap_or_default() };
    let current_strategy = move |name: &str| -> String {
        let s = strategy_of(name);
        if s.fallback.is_empty() {
            "fallback".to_string()
        } else {
            s.fallback
        }
    };
    let aggregate_caps = move |models: &[String]| -> Option<Caps> {
        if models.is_empty() {
            return None;
        }
        let mut vision = false;
        let mut ctx_min: i64 = i64::MAX;
        let mut out_max: i64 = 0;
        let mut first_reasoning = false;
        for (i, m) in models.iter().enumerate() {
            // combos referencing a combo by bare name expand recursively (depth<=6 in Vue); preview has none, caps resolved directly.
            let c = get_caps(m);
            if c.vision {
                vision = true;
            }
            if c.context_window < ctx_min {
                ctx_min = c.context_window;
            }
            if c.max_output > out_max {
                out_max = c.max_output;
            }
            if i == 0 {
                first_reasoning = c.reasoning;
            }
        }
        Some(Caps {
            vision,
            reasoning: first_reasoning,
            context_window: ctx_min,
            max_output: out_max,
        })
    };
    let _ = fmt_compact;
    let filtered_combos = move || -> Vec<Combo> {
        let q = search_query.get().trim().to_lowercase();
        let list = combos.get();
        if q.is_empty() {
            list
        } else {
            list.into_iter()
                .filter(|c| {
                    c.name.to_lowercase().contains(&q)
                        || c.models.iter().any(|m| m.to_lowercase().contains(&q))
                })
                .collect()
        }
    };
    let all_selected = Signal::derive(move || {
        let list = filtered_combos();
        !list.is_empty() && list.iter().all(|c| selected_ids.get().contains(&c.id))
    });
    let filtered_list_sig = Signal::derive(move || filtered_combos());
    let some_selected = move || !selected_ids.get().is_empty();
    let normalized_q = move || search_query.get().trim().to_lowercase();

    let cap_patch = move |key: &str, patch: &dyn Fn(&mut CapEntry)| {
        set_cap_adapter.update(|m| {
            let e = m.entry(key.to_string()).or_default();
            patch(e);
        });
    };
    let cap_entry =
        move |key: &str| -> CapEntry { cap_adapter.get().get(key).cloned().unwrap_or_default() };

    let handle_save_combo = Callback::new(move |_| {
        if saving.get_untracked() {
            return;
        }
        if form_name.get_untracked().trim().is_empty() {
            set_name_error.set("Name is required".into());
            return;
        }
        if !valid_name(&form_name.get_untracked()) {
            set_name_error.set("Only letters, numbers, -, _ and . allowed".into());
            return;
        }
        let editing = editing_id.get_untracked();
        let body = serde_json::json!({
            "name": form_name.get_untracked(),
            "models": form_models.get_untracked(),
        });
        saving.set(true);
        leptos::task::spawn_local(async move {
            let result = if editing.trim().is_empty() {
                crate::api::post_json("/api/combos", &body).await
            } else {
                crate::api::put_json(&format!("/api/combos/{editing}"), &body).await
            };
            saving.set(false);
            match result {
                Ok(_) => {
                    set_editing_id.set(String::new());
                    set_show_create.set(false);
                    refetch_combos.get_value()();
                }
                Err(e) => set_name_error.set(api_error_message(&e)),
            }
        });
    });

    let handle_confirm_delete = Callback::new(move |_| {
        if deleting.get_untracked() {
            return;
        }
        let one_id = delete_id.get_untracked();
        let bulk_ids = if one_id.trim().is_empty() {
            selected_ids.get_untracked()
        } else {
            Vec::new()
        };
        if one_id.trim().is_empty() && bulk_ids.is_empty() {
            set_confirm_msg.set(String::new());
            return;
        }
        deleting.set(true);
        set_bulk_busy.set(true);
        set_page_error.set(String::new());
        leptos::task::spawn_local(async move {
            if !one_id.trim().is_empty() {
                let result =
                    crate::api::delete_json(&format!("/api/combos/{one_id}")).await;
                deleting.set(false);
                set_bulk_busy.set(false);
                set_confirm_msg.set(String::new());
                set_delete_id.set(String::new());
                match result {
                    Ok(_) => refetch_combos.get_value()(),
                    Err(e) => set_page_error.set(api_error_message(&e)),
                }
                return;
            }
            let mut failed = 0usize;
            let mut first_error: Option<String> = None;
            for id in &bulk_ids {
                match crate::api::delete_json(&format!("/api/combos/{id}")).await {
                    Ok(_) => {}
                    Err(e) => {
                        failed += 1;
                        if first_error.is_none() {
                            first_error = Some(api_error_message(&e));
                        }
                    }
                }
            }
            deleting.set(false);
            set_bulk_busy.set(false);
            set_confirm_msg.set(String::new());
            set_delete_id.set(String::new());
            if failed == 0 {
                set_selected_ids.set(Vec::new());
                set_page_error.set(String::new());
            } else if failed == bulk_ids.len() {
                set_page_error.set(first_error.unwrap_or_else(|| {
                    "Permintaan gagal. Silakan coba lagi.".to_string()
                }));
            } else {
                set_page_error.set(format!(
                    "Sebagian penghapusan gagal: {} dari {} gagal. {}",
                    failed,
                    bulk_ids.len(),
                    first_error.unwrap_or_default()
                ));
            }
            refetch_combos.get_value()();
        });
    });

    view! {
        <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
            {move || {
                let msg = page_error.get();
                (!msg.trim().is_empty()).then(|| view! {
                    <p role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{msg}</p>
                })
            }}
            <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                <div class="min-w-0">
                    <p class="text-sm text-text-muted">"Group models under one name, then pick a strategy per combo."</p>
                    <details class="relative mt-2">
                        <summary class="inline-flex cursor-pointer list-none items-center gap-1 rounded-full px-2 py-1 text-xs text-text-muted transition-colors hover:bg-surface-2 hover:text-text-main marker:content-none">
                            <span class="material-symbols-outlined text-[14px]">"info"</span>"Strategy guide"
                        </summary>
                        <div class="absolute left-0 top-full z-50 mt-2 w-[min(22rem,calc(100vw-2rem))] rounded-[14px] border border-border bg-surface p-3 text-xs leading-relaxed shadow-[var(--lg-shadow)]">
                            <dl class="flex flex-col gap-2 text-text-muted">
                                <div><dt class="font-semibold text-text-main">"Fallback"</dt><dd>"Tries models in order; next on failure."</dd></div>
                                <div><dt class="font-semibold text-text-main">"Round Robin"</dt><dd>"Rotates models across requests."</dd></div>
                                <div><dt class="font-semibold text-text-main">"Smart Router"</dt><dd>"Picks the best model first; Smart Switch, Strict Lock and Per-Turn preserve cache."</dd></div>
                                <div><dt class="font-semibold text-text-main">"Fusion"</dt><dd>"All models in parallel plus a judge; best quality, highest cost."</dd></div>
                            </dl>
                        </div>
                    </details>
                    <p class="hidden text-xs text-text-muted mt-3 max-w-2xl">
                        <span class="font-medium text-text-main">"Cursor / Claude Default"</span>" create combos named exactly like those clients' model IDs (e.g. "<code class="font-mono">"composer-2.5"</code>", "<code class="font-mono">"opus"</code>"), seeded with the matching "
                        <code class="font-mono">"cu/…"</code>" or "<code class="font-mono">"cc/…"</code>" route so traffic can hit 9router without the prefix."
                        "Note: Cursor IDE itself often blocks built-in Composer / Grok from Override OpenAI Base URL (\"model does not support custom API\"); add them via Cursor's "
                        <span class="font-medium text-text-main">"Add Custom Model"</span>" using the combo name, or pick a model Cursor allows through the custom endpoint."
                    </p>
                </div>
                <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
                    <div class="relative w-full sm:w-64">
                        <span class="material-symbols-outlined pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-[18px] text-text-muted">"search"</span>
                        <input type="text" placeholder="Search combos…" aria-label="Search combos"
                            class="h-9 w-full rounded-full pl-9 pr-9 text-sm text-text-main lg-inset transition-all duration-150 ease-out placeholder:text-text-muted/70 focus:border-brand-500/40 focus:outline-none focus:ring-2 focus:ring-brand-500/30"
                            prop:value=move || search_query.get()
                            on:input=move |ev| set_search_query.set(event_target_value(&ev)) />
                        {move || (!search_query.get().is_empty()).then(|| view! {
                            <button type="button" aria-label="Clear search" class="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-text-muted transition-colors hover:text-text-main" on:click=move |_| set_search_query.set(String::new())>
                                <span class="material-symbols-outlined text-[16px]">"close"</span>
                            </button>
                        })}
                    </div>
                    <Btn icon="add".to_string() class="w-full sm:w-64 whitespace-nowrap" on_click=Callback::new(move |_| {
                        set_form_name.set(String::new()); set_form_models.set(Vec::new()); set_name_error.set(String::new());
                        set_edit_idx.set(-1); set_editing_id.set(String::new()); set_show_create.set(true);
                    })>"Create Combo"</Btn>
                    <div class="hidden">
                        // ponytail: preset buttons hidden in Vue asal; tombol di bawah hanya dekorasi hidden.
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="edit_note".to_string() disabled=true class="w-full whitespace-nowrap">"Cursor Default"</Btn>
                        <Btn variant=BtnVariant::Secondary size=BtnSize::Sm icon="smart_toy".to_string() disabled=true class="w-full whitespace-nowrap">"Claude Default"</Btn>
                    </div>
                </div>
            </div>

            <Show when=move || combos.get().is_empty()>
                <Card>
                    <div class="text-center py-12">
                        <div class="inline-flex items-center justify-center w-16 h-16 rounded-full bg-primary/10 text-primary mb-4">
                            <span class="material-symbols-outlined text-[32px]">"layers"</span>
                        </div>
                        <p class="text-text-main font-medium mb-1">"No combos yet"</p>
                        <p class="text-sm text-text-muted mb-4">"Create model combos with fallback support"</p>
                        <Btn icon="add".to_string() class="w-full sm:w-auto" on_click=Callback::new(move |_| {
                            set_form_name.set(String::new()); set_form_models.set(Vec::new()); set_name_error.set(String::new());
                            set_edit_idx.set(-1); set_editing_id.set(String::new()); set_show_create.set(true);
                        })>"Create Combo"</Btn>
                    </div>
                </Card>
            </Show>

            <Show when=move || !combos.get().is_empty()>
                <div class="flex flex-col gap-3">
                    <div class="flex min-w-0 flex-col gap-2 rounded-lg border border-black/5 bg-black/[0.015] px-3 py-2 dark:border-white/5 dark:bg-white/[0.02] sm:flex-row sm:items-center sm:justify-between">
                        <label class="flex cursor-pointer items-center gap-2 text-xs text-text-muted hover:text-primary select-none">
                            <input type="checkbox" class="h-3.5 w-3.5 rounded border-gray-300 text-primary focus:ring-primary"
                                prop:checked=move || all_selected.get()
                                on:change=move |_| {
                                    if all_selected.get() {
                                        set_selected_ids.set(Vec::new());
                                    } else {
                                        set_selected_ids.set(filtered_list_sig.get().iter().map(|c| c.id.clone()).collect());
                                    }
                                } />
                            {move || if some_selected() {
                                view! { <span>{format!("{} selected", selected_ids.get().len())}</span> }.into_any()
                            } else {
                                view! { <span>{format!("Select all ({})", filtered_list_sig.get().len())}</span> }.into_any()
                            }}
                        </label>
                        <div class="flex min-w-0 flex-wrap items-center gap-2">
                            {move || (!normalized_q().is_empty()).then(|| view! {
                                <span class="text-xs text-text-muted">{format!("Showing {}/{}", filtered_list_sig.get().len(), combos.get().len())}</span>
                            })}
                            {move || some_selected().then(|| view! {
                                <div class="w-full min-w-[160px] sm:w-[200px]">
                                    <select class="w-full py-1.5 px-3.5 pr-10 lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 text-xs"
                                        disabled=bulk_busy
                                        on:change=move |ev| {
                                            let v = event_target_value(&ev);
                                            if v.is_empty() { return; }
                                            for c in combos.get().iter().filter(|c| selected_ids.get().contains(&c.id)) {
                                                let nm = c.name.clone();
                                                set_strategies.update(|m| {
                                                    if v == "fallback" {
                                                        m.remove(&nm);
                                                    } else {
                                                        let e = m.entry(nm.clone()).or_default();
                                                        e.fallback = v.clone();
                                                    }
                                                });
                                            }
                                            // ponytail: bulk strategy asal save settings via API; static preview -> state lokal saja.
                                        }>
                                        <option value="" disabled>"Set strategy…"</option>
                                        {STRATEGIES.iter().map(|(v, l)| view! { <option value=*v>{*l}</option> }).collect_view()}
                                    </select>
                                </div>
                                <Btn variant=BtnVariant::Danger size=BtnSize::Sm icon="delete".to_string() disabled=Signal::derive(move || bulk_busy.get()) class="whitespace-nowrap"
                                    on_click=Callback::new(move |_| {
                                        let n = selected_ids.get().len();
                                        set_page_error.set(String::new());
                                        set_delete_id.set(String::new());
                                        set_confirm_title.set("Delete Selected Combos".into());
                                        set_confirm_msg.set(format!("Delete {} {}? This cannot be undone.", n, if n == 1 { "selected combo" } else { "selected combos" }));
                                        set_confirm_text.set("Delete".into());
                                    })>{format!("Delete ({})", selected_ids.get().len())}</Btn>
                                <Btn variant=BtnVariant::Ghost size=BtnSize::Sm disabled=Signal::derive(move || bulk_busy.get()) on_click=Callback::new(move |_| set_selected_ids.set(Vec::new()))>"Clear"</Btn>
                            })}
                        </div>
                    </div>

                    <div class="flex flex-col gap-3">
                        <Show when=move || filtered_list_sig.get().is_empty()>
                            <Card>
                                <div class="text-center py-10">
                                    <p class="text-text-main font-medium mb-1">{move || format!("No combos match “{}”", search_query.get().trim())}</p>
                                    <p class="text-sm text-text-muted mb-4">{move || format!("Try a shorter query, or clear the search to see all {} combos.", combos.get().len())}</p>
                                    <Btn variant=BtnVariant::Secondary on_click=Callback::new(move |_| set_search_query.set(String::new()))>"Clear search"</Btn>
                                </div>
                            </Card>
                        </Show>
                        {move || filtered_list_sig.get().into_iter().map(|combo| {
                            let cid = combo.id.clone();
                            let cname = combo.name.clone();
                            let cmodels = combo.models.clone();
                            let strat = current_strategy(&cname);
                            let strat_s = strategy_of(&cname);
                            let combo_caps = aggregate_caps(&cmodels);
                            let sel = selected_ids.get().contains(&cid);
                            let cid_checked = cid.clone();
                            let cid_change = cid.clone();
                            let cname_judge = cname.clone();
                            let cname_router_reset = cname.clone();
                            let cid_judge = cid.clone();
                            let cid_router = cid.clone();
                            let cname_policy = cname.clone();
                            let cname_reset = cname.clone();
                            let cname_select = cname.clone();
                            let cname_change = cname.clone();
                            let cid_copy = cid.clone();
                            let cid_icon = cid.clone();
                            let cid_edit = cid.clone();
                            let cid_delete = cid.clone();
                            let cname_delete = cname.clone();
                            view! {
                                <Card pad=Pad::Sm class=format!("group {}", if sel { "ring-1 ring-primary/40 bg-primary/[0.03]" } else { "" })>
                                    <div class="flex min-w-0 flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                                        <div class="flex min-w-0 flex-1 items-start gap-3 sm:items-center">
                                            <label class="flex shrink-0 items-center pt-1 sm:pt-0 cursor-pointer" title="Select combo">
                                                <input type="checkbox" class="h-4 w-4 rounded border-gray-300 text-primary focus:ring-primary"
                                                    aria-label=format!("Select {cname}")
                                                    prop:checked=move || selected_ids.get().contains(&cid_checked)
                                                    on:change=move |_| set_selected_ids.update(|v: &mut Vec<String>| {
                                                        if v.contains(&cid_change) { v.retain(|x| x != &cid_change); } else { v.push(cid_change.clone()); }
                                                    }) />
                                            </label>
                                            <div class="size-8 rounded-lg bg-primary/10 flex items-center justify-center shrink-0">
                                                <span class="material-symbols-outlined text-primary text-[18px]">"layers"</span>
                                            </div>
                                            <div class="min-w-0 flex-1">
                                                <code class="block truncate font-mono text-sm font-medium">{cname.clone()}</code>
                                                <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1">
                                                    {(cmodels.is_empty()).then(|| view! { <span class="text-xs text-text-muted italic">"No models"</span> })}
                                                    {cmodels.iter().take(3).map(|m| {
                                                        let c = get_caps(m);
                                                        view! {
                                                            <code class="inline-flex items-center gap-1 rounded bg-black/5 px-1.5 py-0.5 font-mono text-xs text-text-muted dark:bg-white/5">
                                                                <span>{m.clone()}</span>
                                                                {caps_badges(c.vision, c.reasoning)}
                                                            </code>
                                                        }
                                                    }).collect_view()}
                                                    {(cmodels.len() > 3).then(|| view! { <span class="text-[10px] text-text-muted">{format!("+{} more", cmodels.len() - 3)}</span> })}
                                                </div>
                                                {combo_caps.map(|cc| view! {
                                                    <div class="mt-1 flex items-center gap-2 text-[10px] text-text-muted">
                                                        <span>{format!("ctx {}", fmt_k(cc.context_window))}</span>
                                                        <span class="opacity-40">"·"</span>
                                                        <span>{format!("max {}", fmt_k(cc.max_output))}</span>
                                                    </div>
                                                })}
                                                {(strat == "fusion").then(|| view! {
                                                    <div class="mt-2 flex min-w-0 flex-wrap items-center gap-1.5">
                                                        <span class="text-[11px] font-medium text-text-muted">"Judge"</span>
                                                        <button type="button" class="inline-flex max-w-full items-center gap-1 rounded border border-dashed border-primary/40 px-1.5 py-0.5 font-mono text-[11px] text-primary hover:border-primary hover:bg-primary/5 transition-colors" title="Pick the model that fuses panel answers"
                                                            on:click=move |_| { set_picker_combo_id.set(cid_judge.clone()); set_picker_ctx.set("judge".into()); set_picker_title.set("Select Judge Model".into()); set_picker_search.set(String::new()); set_picker_open.set(true); }>
                                                            <span class="material-symbols-outlined text-[13px]">"gavel"</span>
                                                            <span class="truncate">{if strat_s.judge_model.is_empty() { format!("Auto — {}", cmodels.first().cloned().unwrap_or_else(|| "first model".into())) } else { strat_s.judge_model.clone() }}</span>
                                                        </button>
                                                        {(!strat_s.judge_model.is_empty()).then(|| view! {
                                                            <button type="button" class="p-0.5 rounded text-text-muted hover:text-red-500 hover:bg-red-500/10 transition-colors" title="Reset judge to Auto"
                                                                on:click=move |_| set_strategies.update(|m| { if let Some(e) = m.get_mut(&cname_judge) { e.judge_model = String::new(); } })>
                                                                <span class="material-symbols-outlined text-[13px]">"close"</span>
                                                            </button>
                                                        })}
                                                    </div>
                                                })}
                                                {(strat == "smart").then(|| {
                                                    let router_eff = if strat_s.router_model.is_empty() { "oc/jev-1.13-free".to_string() } else { strat_s.router_model.clone() };
                                                    let prefix = router_eff.split('/').next().unwrap_or("").to_string();
                                                    let pid = resolve_provider(&prefix);
                                                    let ready = pid == "opencode";
                                                    view! {
                                                        <div class="mt-2 flex min-w-0 flex-wrap items-center gap-1.5">
                                                            <span class="text-[11px] font-medium text-text-muted">"Router"</span>
                                                            <button type="button" class="inline-flex max-w-full items-center gap-1 rounded border border-dashed border-primary/40 px-1.5 py-0.5 font-mono text-[11px] text-primary hover:border-primary hover:bg-primary/5 transition-colors" title="Pick the System One model that decides model routing"
                                                                on:click=move |_| { set_picker_combo_id.set(cid_router.clone()); set_picker_ctx.set("router".into()); set_picker_title.set("Select System One Router Model".into()); set_picker_search.set(String::new()); set_picker_open.set(true); }>
                                                                <span class="material-symbols-outlined text-[13px]">"psychology"</span>
                                                                <span class="truncate">{if strat_s.router_model.is_empty() { "Auto — oc/jev-1.13-free".to_string() } else { strat_s.router_model.clone() }}</span>
                                                            </button>
                                                            {ready.then(|| view! { <Badge variant=BadgeVariant::Success dot=true>"Ready (Free)"</Badge> })}
                                                            {(!ready).then(|| view! {
                                                                <span class="inline-flex items-center gap-1">
                                                                    <Badge variant=BadgeVariant::Error dot=true>"Not configured"</Badge>
                                                                    <a href=format!("/dashboard/media-providers/systemone/{pid}") class="text-[10px] text-primary hover:underline font-medium" title="Configure in Media Providers">"Configure"</a>
                                                                </span>
                                                            })}
                                                            <button type="button" class="inline-flex items-center gap-1 rounded border border-border/70 bg-black/[0.02] dark:bg-white/[0.02] px-2 py-0.5 text-[11px] text-text-main hover:border-primary/50 hover:bg-primary/5 transition-colors" title="Configure routing policy and prompt cache retention"
                                                                on:click=move |_| {
                                                                    let s2 = strategy_of(&cname_policy);
                                                                    let mut pol = if !s2.smart_policy.is_empty() { s2.smart_policy.clone() } else if s2.session_sticky == Some(false) { "per-turn".into() } else { "smart".into() };
                                                                    if pol.starts_with("smart-switch") { pol = "smart".into(); }
                                                                    let raw = if s2.threshold == 0.0 { 80.0 } else { s2.threshold };
                                                                    let parsed = if raw <= 1.1 { (raw * 100.0).round() as i64 } else { raw.round() as i64 };
                                                                    set_policy_combo.set(cname_policy.clone());
                                                                    set_policy_sel.set(pol);
                                                                    set_policy_thresh.set(if parsed == 0 { 80 } else { parsed });
                                                                    set_policy_open.set(true);
                                                                }>
                                                                <span class="material-symbols-outlined text-[13px] text-text-muted">"tune"</span>
                                                                <span class="font-medium">{policy_label(&strat_s)}</span>
                                                            </button>
                                                            {(!strat_s.router_model.is_empty()).then(|| view! {
                                                                <button type="button" class="p-0.5 rounded text-text-muted hover:text-red-500 hover:bg-red-500/10 transition-colors" title="Reset router to Auto"
                                                                    on:click=move |_| set_strategies.update(|m| { if let Some(e) = m.get_mut(&cname_reset) { e.router_model = String::new(); } })>
                                                                    <span class="material-symbols-outlined text-[13px]">"close"</span>
                                                                </button>
                                                            })}
                                                        </div>
                                                    }
                                                })}
                                            </div>
                                        </div>
                                        <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center sm:gap-3 sm:shrink-0">
                                            <div class="w-full sm:w-[200px]">
                                                <select class="w-full py-1.5 px-3.5 pr-10 lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 text-xs"
                                                    prop:value=move || current_strategy(&cname_select)
                                                    on:change=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        // ponytail: strategy per-combo asal save via API; static preview -> state lokal saja.
                                                        set_strategies.update(|m| {
                                                            if v == "fallback" { m.remove(&cname_change); }
                                                            else { let e = m.entry(cname_change.clone()).or_default(); e.fallback = v.clone(); }
                                                        });
                                                    }>
                                                    {STRATEGIES.iter().map(|(v, l)| view! { <option value=*v>{*l}</option> }).collect_view()}
                                                </select>
                                            </div>
                                            <div class="grid grid-cols-3 gap-1 sm:flex">
                                                <button type="button" class="flex flex-col items-center rounded px-2 py-1 text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" title="Copy combo name"
                                                    on:click=move |_| {
                                                        // ponytail: copy asal memakai useCopyToClipboard (navigator.clipboard); static preview tidak menulis clipboard, hanya menandai salin lokal.
                                                        set_copied_id.set(format!("combo-{cid_copy}"));
                                                    }>
                                                    <span class="material-symbols-outlined text-[18px]">{move || if copied_id.get() == format!("combo-{cid_icon}") { "check" } else { "content_copy" }}</span>
                                                    <span class="text-[10px] leading-tight">"Copy"</span>
                                                </button>
                                                <button type="button" class="flex flex-col items-center rounded px-2 py-1 text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" title="Edit"
                                                    on:click=move |_| {
                                                        let c = combos.get().into_iter().find(|x| x.id == cid_edit);
                                                        set_form_name.set(c.as_ref().map(|x| x.name.clone()).unwrap_or_default());
                                                        set_form_models.set(c.map(|x| x.models).unwrap_or_default());
                                                        set_name_error.set(String::new()); set_edit_idx.set(-1); set_editing_id.set(cid_edit.clone());
                                                    }>
                                                    <span class="material-symbols-outlined text-[18px]">"edit"</span>
                                                    <span class="text-[10px] leading-tight">"Edit"</span>
                                                </button>
                                                <button type="button" class="flex flex-col items-center rounded px-2 py-1 text-red-500 transition-colors hover:bg-red-500/10" title="Delete"
                                                    on:click=move |_| {
                                                        set_page_error.set(String::new());
                                                        set_delete_id.set(cid_delete.clone());
                                                        set_confirm_title.set("Delete Combo".into());
                                                        set_confirm_msg.set(format!("Delete combo \"{}\"?", cname_delete));
                                                        set_confirm_text.set("Confirm".into());
                                                    }>
                                                    <span class="material-symbols-outlined text-[18px]">"delete"</span>
                                                    <span class="text-[10px] leading-tight">"Delete"</span>
                                                </button>
                                            </div>
                                        </div>
                                    </div>
                                </Card>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </Show>

            <div class="flex flex-col gap-3">
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                    <div class="min-w-0">
                        <p class="text-sm font-medium">"Vision Adapter"</p>
                        <p class="text-xs text-text-muted mt-0.5">"Your model can't read image/audio? Auto-switches to a model in the pool below."</p>
                    </div>
                </div>
                <div class="flex flex-col gap-4">
                    {move || {
                        let caps_meta: Vec<(&str, &str, &str, &str)> = vec![
                            ("vision", "Vision", "visibility", "images (png, jpg, webp, …)"),
                            ("audioInput", "Audio", "graphic_eq", "audio input"),
                        ];
                        caps_meta.into_iter().map(|(key, label, icon, desc)| {
                            let entry = cap_entry(key);
                            let enabled_sig = Signal::derive(move || cap_adapter.get().get(key).map(|e| e.enabled).unwrap_or(true));
                            let rr_sig = Signal::derive(move || cap_adapter.get().get(key).map(|e| e.round_robin).unwrap_or(false));
                            let models_sig = Signal::derive(move || cap_adapter.get().get(key).map(|e| e.models.clone()).unwrap_or_default());
                            view! {
                                <Card pad=Pad::Sm class=format!("group {}", if entry.enabled { "" } else { "opacity-50" })>
                                    <div class="flex min-w-0 flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                                        <div class="flex min-w-0 flex-1 items-start gap-2.5 sm:items-center">
                                            <ToggleBtn checked=enabled_sig small=false
                                                on_change=Callback::new(move |v: bool| cap_patch(key, &move |e: &mut CapEntry| e.enabled = v)) />
                                            <div class="size-8 rounded-lg bg-primary/10 flex items-center justify-center shrink-0">
                                                <span class="material-symbols-outlined text-primary text-[18px]">{icon}</span>
                                            </div>
                                            <div class="min-w-0 flex-1">
                                                <div class="flex items-center gap-1.5">
                                                    <code class="font-mono text-sm font-medium">{label}</code>
                                                    <span class="text-[10px] text-text-muted">{format!("— {desc}")}</span>
                                                </div>
                                            </div>
                                        </div>
                                        <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center sm:gap-3 sm:shrink-0">
                                            <label class="flex items-center gap-1.5 text-xs text-text-muted cursor-pointer select-none">
                                                <ToggleBtn checked=rr_sig small=false disabled=Signal::derive(move || !cap_entry(key).enabled)
                                                    on_change=Callback::new(move |v: bool| cap_patch(key, &move |e: &mut CapEntry| e.round_robin = v)) />
                                                <span>"Round"</span>
                                            </label>
                                            <Btn icon="add".to_string() variant=BtnVariant::Ghost size=BtnSize::Sm disabled=Signal::derive(move || !cap_entry(key).enabled)
                                                on_click=Callback::new(move |_| {
                                                    set_picker_combo_id.set(String::new());
                                                    set_picker_ctx.set(format!("cap:{key}"));
                                                    set_picker_title.set(if key == "vision" { "Add Vision Model".into() } else { "Add Audio Model".into() });
                                                    set_picker_search.set(String::new());
                                                    set_picker_open.set(true);
                                                })>"Add Model"</Btn>
                                        </div>
                                    </div>
                                    {move || if models_sig.get().is_empty() { view! {
                                        <div class="mt-3 py-2 text-center text-xs text-text-muted italic">{format!("No models in pool (will fallback to {DEFAULT_FALLBACK})")}</div>
                                    }.into_any() } else { view! {
                                        <div class="mt-3 overflow-hidden rounded-lg border border-border/50">
                                            <table class="w-full text-left text-xs">
                                                <thead>
                                                    <tr class="border-b border-border/40 bg-black/[0.02] text-text-muted dark:bg-white/[0.02]">
                                                        <th class="w-12 px-3 py-1.5 font-medium text-center">"#"</th>
                                                        <th class="px-3 py-1.5 font-medium">"Model"</th>
                                                        <th class="w-24 px-3 py-1.5 font-medium text-center">"Order"</th>
                                                        <th class="w-12 px-3 py-1.5 font-medium text-right" />
                                                    </tr>
                                                </thead>
                                                <tbody class="divide-y divide-border/30 font-mono">
                                                    {move || models_sig.get().iter().enumerate().map(|(index, model)| {
                                                        let c = get_caps(model);
                                                        let en = cap_entry(key).enabled;
                                                        let last = models_sig.get().len().saturating_sub(1);
                                                        view! {
                                                            <tr class="hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors">
                                                                <td class="px-3 py-2 text-center text-text-muted text-[11px] font-sans">{format!("#{}", index + 1)}</td>
                                                                <td class="px-3 py-2 text-text-main">
                                                                    <div class="flex items-center gap-1.5 flex-wrap">
                                                                        <span class="truncate">{model.clone()}</span>
                                                                        {caps_badges(c.vision, c.reasoning)}
                                                                        {(model.as_str() == DEFAULT_FALLBACK).then(|| view! {
                                                                            <span class="rounded bg-emerald-500/10 px-1.5 py-0.5 font-sans text-[10px] font-medium text-emerald-700 dark:text-emerald-400">"free default"</span>
                                                                        })}
                                                                    </div>
                                                                </td>
                                                                <td class="px-3 py-2 text-center">
                                                                    <div class="inline-flex items-center gap-1">
                                                                        <button type="button" disabled=move || !en || index == 0
                                                                            class=move || format!("p-1 rounded transition-colors {}", if !en || index == 0 { "text-text-muted/20 cursor-not-allowed" } else { "text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" })
                                                                            title="Move up"
                                                                            on:click=move |_| cap_patch(key, &move |e: &mut CapEntry| {
                                                                                if index > 0 && index < e.models.len() { e.models.swap(index, index - 1); }
                                                                            })><span class="material-symbols-outlined text-[16px] leading-none">"arrow_upward"</span></button>
                                                                        <button type="button" disabled=move || !en || index == last
                                                                            class=move || format!("p-1 rounded transition-colors {}", if !en || index == last { "text-text-muted/20 cursor-not-allowed" } else { "text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" })
                                                                            title="Move down"
                                                                            on:click=move |_| cap_patch(key, &move |e: &mut CapEntry| {
                                                                                if index + 1 < e.models.len() { e.models.swap(index, index + 1); }
                                                                            })><span class="material-symbols-outlined text-[16px] leading-none">"arrow_downward"</span></button>
                                                                    </div>
                                                                </td>
                                                                <td class="px-3 py-2 text-right">
                                                                    <button type="button" disabled=!en
                                                                        class=format!("p-1 rounded transition-colors {}", if en { "text-text-muted hover:text-red-500 hover:bg-red-500/10" } else { "text-text-muted/20 cursor-not-allowed" })
                                                                        title="Remove model"
                                                                        on:click=move |_| cap_patch(key, &move |e: &mut CapEntry| {
                                                                            if index < e.models.len() { e.models.remove(index); }
                                                                            if e.models.is_empty() { e.models.push(DEFAULT_FALLBACK.to_string()); }
                                                                        })><span class="material-symbols-outlined text-[16px] leading-none">"close"</span></button>
                                                                </td>
                                                            </tr>
                                                        }
                                                    }).collect_view()}
                                                </tbody>
                                            </table>
                                        </div>
                                    }.into_any() }}
                                </Card>
                            }
                        }).collect_view()
                    }}
                </div>
            </div>

            <Modal open=Signal::derive(move || show_create.get() || !editing_id.get().is_empty())
                title=move || if editing_id.get().is_empty() { "Create Combo".to_string() } else { "Edit Combo".to_string() }
                size=ModalSize::Md
                on_close=Callback::new(move |_| { set_editing_id.set(String::new()); set_show_create.set(false); })>
                <div class="flex flex-col gap-3">
                    <div>
                        <TextInput value=form_name label="Combo Name".to_string() placeholder="my-combo".to_string()
                            error=name_error
                            on_input=Callback::new(move |v: String| {
                                set_form_name.set(v.clone());
                                if !v.is_empty() {
                                    if v.trim().is_empty() { set_name_error.set("Name is required".into()); }
                                    else if !valid_name(&v) { set_name_error.set("Only letters, numbers, -, _ and . allowed".into()); }
                                    else { set_name_error.set(String::new()); }
                                } else { set_name_error.set(String::new()); }
                            }) />
                        <p class="text-[10px] text-text-muted mt-0.5">"Only letters, numbers, -, _ and . allowed"</p>
                    </div>
                    <div>
                        <label class="text-sm font-medium mb-1.5 block">"Models"</label>
                        {move || if form_models.get().is_empty() { view! {
                            <div class="text-center py-4 border border-dashed border-black/10 dark:border-white/10 rounded-lg bg-black/[0.01] dark:bg-white/[0.01]">
                                <span class="material-symbols-outlined text-text-muted text-xl mb-1">"layers"</span>
                                <p class="text-xs text-text-muted">"No models added yet"</p>
                            </div>
                        }.into_any() } else { view! {
                            <div class="flex max-h-[55vh] min-w-0 flex-col gap-1 overflow-y-auto sm:max-h-[350px]">
                                {move || form_models.get().into_iter().enumerate().map(|(index, model)| {
                                    let model_edit = model.clone();
                                    let model_show = model.clone();
                                    let model_click = model.clone();
                                    view! {
                                    <div class="group flex min-w-0 items-center gap-1.5 rounded-md px-2 py-1 bg-black/[0.02] hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04] transition-colors">
                                        <button type="button" class="cursor-grab touch-none p-0.5 rounded text-text-muted hover:text-primary active:cursor-grabbing shrink-0" title="Drag to reorder">
                                            <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><circle cx="9" cy="4" r="2" /><circle cx="15" cy="4" r="2" /><circle cx="9" cy="12" r="2" /><circle cx="15" cy="12" r="2" /><circle cx="9" cy="20" r="2" /><circle cx="15" cy="20" r="2" /></svg>
                                        </button>
                                        <span class="text-[10px] font-medium text-text-muted w-3 text-center shrink-0">{format!("{}", index + 1)}</span>
                                        {move || if edit_idx.get() as usize == index { view! {
                                            <input class="min-w-0 flex-1 rounded border border-primary/40 bg-white px-1.5 py-0.5 font-mono text-xs text-text-main outline-none dark:bg-black/20"
                                                prop:value=move || edit_draft.get()
                                                on:input=move |ev| set_edit_draft.set(event_target_value(&ev))
                                                on:blur=move |_| {
                                                    let t = edit_draft.get().trim().to_string();
                                                    if !t.is_empty() { set_form_models.update(|ms| { if index < ms.len() { ms[index] = t.clone(); } }); }
                                                    set_edit_idx.set(-1);
                                                }
                                                on:keydown=move |ev: leptos::web_sys::KeyboardEvent| {
                                                    if ev.key() == "Enter" {
                                                        let t = edit_draft.get().trim().to_string();
                                                        if !t.is_empty() { set_form_models.update(|ms| { if index < ms.len() { ms[index] = t.clone(); } }); }
                                                        set_edit_idx.set(-1);
                                                    } else if ev.key() == "Escape" { set_edit_idx.set(-1); }
                                                } />
                                        }.into_any() } else { view! {
                                            <div class="min-w-0 flex-1 cursor-text truncate rounded px-1.5 py-0.5 font-mono text-xs text-text-main hover:bg-black/5 dark:hover:bg-white/5" title="Click to edit"
                                                on:click={ let m_click = model_click.clone(); move |_| { set_edit_idx.set(index as i64); set_edit_draft.set(m_click.clone()); } }>{model_show.clone()}</div>
                                        }.into_any() }}
                                        <div class="flex shrink-0 items-center gap-0.5">
                                            <button type="button" disabled=index==0
                                                class=format!("p-0.5 rounded {}", if index == 0 { "text-text-muted/20 cursor-not-allowed" } else { "text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" })
                                                title="Move up"
                                                on:click=move |_| set_form_models.update(|ms| { if index > 0 && index < ms.len() { ms.swap(index, index - 1); } })>
                                                <span class="material-symbols-outlined text-[12px]">"arrow_upward"</span>
                                            </button>
                                            <button type="button" disabled=index+1>=form_models.get().len()
                                                class=format!("p-0.5 rounded {}", if index + 1 >= form_models.get().len() { "text-text-muted/20 cursor-not-allowed" } else { "text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" })
                                                title="Move down"
                                                on:click=move |_| set_form_models.update(|ms| { if index + 1 < ms.len() { ms.swap(index, index + 1); } })>
                                                <span class="material-symbols-outlined text-[12px]">"arrow_downward"</span>
                                            </button>
                                        </div>
                                        <button type="button" class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 transition-all" title="Remove"
                                            on:click=move |_| set_form_models.update(|ms| { if index < ms.len() { ms.remove(index); } })>
                                            <span class="material-symbols-outlined text-[12px]">"close"</span>
                                        </button>
                                    </div>
                                    }
                                }).collect_view()}
                            </div>
                        }.into_any() }}
                        <button type="button" class="w-full mt-2 py-2 border border-dashed border-black/10 dark:border-white/10 rounded-lg text-xs text-primary font-medium hover:text-primary hover:border-primary/50 transition-colors flex items-center justify-center gap-1"
                            on:click=move |_| { set_picker_combo_id.set(String::new()); set_picker_ctx.set("form".into()); set_picker_title.set("Add Model to Combo".into()); set_picker_search.set(String::new()); set_picker_open.set(true); }>
                            <span class="material-symbols-outlined text-[16px]">"add"</span>"Add Model"
                        </button>
                    </div>
                    <div class="flex flex-col gap-2 pt-1 sm:flex-row">
                        <Btn variant=BtnVariant::Ghost size=BtnSize::Sm class="w-full flex-1" on_click=Callback::new(move |_| { set_editing_id.set(String::new()); set_show_create.set(false); })>"Cancel"</Btn>
                        <Btn size=BtnSize::Sm class="w-full flex-1" disabled=Signal::derive(move || saving.get() || form_name.get().trim().is_empty() || !name_error.get().is_empty())
                            on_click=handle_save_combo>{move || if editing_id.get().is_empty() { "Create".to_string() } else { "Save".to_string() }}</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=picker_open title=picker_title size=ModalSize::Lg on_close=Callback::new(move |_| set_picker_open.set(false))>
                <div class="flex flex-col gap-3">
                    <TextInput value=picker_search placeholder="Search models…".to_string() on_input=Callback::new(move |v: String| set_picker_search.set(v)) />
                    <div class="flex flex-col gap-1 max-h-[50vh] overflow-y-auto">
                        {move || {
                            let q = picker_search.get().trim().to_lowercase();
                            let list: Vec<(&str, &str)> = if q.is_empty() { PREVIEW_MODELS.to_vec() } else { PREVIEW_MODELS.iter().copied().filter(|(v, _)| v.to_lowercase().contains(&q)).collect() };
                            let ctx = picker_ctx.get();
                            let added: Vec<String> = if ctx == "judge" {
                                let c = combos.get().into_iter().find(|x| x.id == picker_combo_id.get());
                                c.map(|x| { let s = strategy_of(&x.name); if s.judge_model.is_empty() { vec![] } else { vec![s.judge_model] } }).unwrap_or_default()
                            } else if ctx == "router" {
                                let c = combos.get().into_iter().find(|x| x.id == picker_combo_id.get());
                                c.map(|x| { let s = strategy_of(&x.name); if s.router_model.is_empty() { vec![] } else { vec![s.router_model] } }).unwrap_or_default()
                            } else if ctx.starts_with("cap:") {
                                cap_adapter.get().get(&ctx[4..]).map(|e| e.models.clone()).unwrap_or_default()
                            } else if ctx == "form" {
                                form_models.get()
                            } else { Vec::new() };
                            if list.is_empty() {
                                view! { <p class="text-sm text-text-muted text-center py-4">"No models match your search."</p> }.into_any()
                            } else {
                                list.into_iter().map(|(value, _label)| {
                                    let ctx_remove = ctx.clone();
                                    let ctx_add = ctx.clone();
                                    let value_s = value.to_string();
                                    let is_added = added.contains(&value_s);
                                    view! {
                                        <div class="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5 hover:bg-black/[0.03] dark:hover:bg-white/[0.05]">
                                            <span class="font-mono text-sm text-text-main truncate">{value}</span>
                                            {is_added.then(|| view! {
                                                <Btn size=BtnSize::Sm variant=BtnVariant::Secondary on_click=Callback::new(move |_| {
                                                    if ctx_remove.starts_with("cap:") {
                                                        let key = ctx_remove[4..].to_string();
                                                        cap_patch(&key, &move |e: &mut CapEntry| {
                                                            e.models.retain(|m| m != value);
                                                            if e.models.is_empty() { e.models.push(DEFAULT_FALLBACK.to_string()); }
                                                        });
                                                    } else if ctx_remove == "form" {
                                                        set_form_models.update(|ms| ms.retain(|m| m != value));
                                                    }
                                                })>"Remove"</Btn>
                                            })}
                                            {(!is_added).then(|| view! {
                                                <Btn size=BtnSize::Sm variant=BtnVariant::Ghost on_click=Callback::new(move |_| {
                                                    if ctx_add == "judge" {
                                                        if let Some(c) = combos.get().into_iter().find(|x| x.id == picker_combo_id.get()) {
                                                            set_strategies.update(|m| { let e = m.entry(c.name.clone()).or_default(); e.judge_model = value.to_string(); });
                                                        }
                                                        set_picker_open.set(false);
                                                    } else if ctx_add == "router" {
                                                        if let Some(c) = combos.get().into_iter().find(|x| x.id == picker_combo_id.get()) {
                                                            set_strategies.update(|m| { let e = m.entry(c.name.clone()).or_default(); e.router_model = value.to_string(); });
                                                        }
                                                        set_picker_open.set(false);
                                                    } else if ctx_add.starts_with("cap:") {
                                                        let key = ctx_add[4..].to_string();
                                                        cap_patch(&key, &move |e: &mut CapEntry| { if !e.models.iter().any(|m| m == value) { e.models.push(value.to_string()); } });
                                                    } else if ctx_add == "form" {
                                                        set_form_models.update(|ms| { if !ms.iter().any(|m| m == value) { ms.push(value.to_string()); } });
                                                    }
                                                })>"Add"</Btn>
                                            })}
                                        </div>
                                    }
                                }).collect_view().into_any()
                            }
                        }}
                    </div>
                    <div class="flex justify-end">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_picker_open.set(false))>"Close"</Btn>
                    </div>
                </div>
            </Modal>

            <Modal open=policy_open title=move || format!("Router Policy — {}", if policy_combo.get().is_empty() { "Combo".to_string() } else { policy_combo.get() })
                size=ModalSize::Lg on_close=Callback::new(move |_| set_policy_open.set(false))>
                <div class="flex flex-col gap-4">
                    <p class="text-xs text-text-muted">"Choose how the System One router manages model selection across conversation turns:"</p>
                    <div class="flex flex-col gap-2.5">
                        {move || {
                            let policies: Vec<(&str, &str, &str, BadgeVariant, &str, &str, bool)> = vec![
                                ("smart", "Smart Switch", "Adaptive ≥80%", BadgeVariant::Success, "auto_mode", "Preserves warm prompt cache across turns. Seamlessly switches models if the conversation topic shifts with high confidence (≥80%).", true),
                                ("strict", "Strict Lock", "1 Task = 1 Session", BadgeVariant::Default, "lock", "Evaluates System One on turn 1, then locks that model for the entire session. Adds +0ms latency and zero extra router calls (100% prompt cache reuse).", false),
                                ("per-turn", "Per-Turn", "Dynamic", BadgeVariant::Default, "refresh", "Evaluates System One independently on every prompt without session stickiness.", false),
                                ("custom", "Custom Threshold", "Adaptive", BadgeVariant::Default, "tune", "Configure your own confidence threshold required to trigger a model switch.", false),
                            ];
                            policies.into_iter().map(|(id, title, badge, bv, icon, desc, rec)| {
                                let is_sel = move || policy_sel.get() == id;
                                let badge_txt = if id == "custom" { format!("Adaptive ≥{}%", policy_thresh.get()) } else { badge.to_string() };
                                view! {
                                    <div role="radio" aria-checked=is_sel tabindex="0"
                                        class=move || format!("flex cursor-pointer items-start gap-3 rounded-[14px] border p-3 transition-colors {}", if is_sel() { "border-primary bg-primary/[0.03]" } else { "border-border hover:border-primary/40" })
                                        on:click=move |_| set_policy_sel.set(id.to_string())
                                        on:keydown=move |ev: leptos::web_sys::KeyboardEvent| { if ev.key() == "Enter" || ev.key() == " " { ev.prevent_default(); set_policy_sel.set(id.to_string()); } }>
                                        <span class="material-symbols-outlined text-[18px] text-primary mt-0.5">{icon}</span>
                                        <div class="min-w-0 flex-1">
                                            <div class="flex flex-wrap items-center gap-2">
                                                <span class="font-medium text-sm">{title}</span>
                                                <Badge variant=bv>{badge_txt}</Badge>
                                                {rec.then(|| view! { <Badge variant=BadgeVariant::Primary>"Recommended"</Badge> })}
                                            </div>
                                            <p class="text-xs text-text-muted mt-1">{desc}</p>
                                        </div>
                                        <span class=move || format!("mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full border {}", if is_sel() { "border-primary bg-primary text-white" } else { "border-border" })>
                                            {move || is_sel().then(|| view! { <span class="material-symbols-outlined text-[12px]">"check"</span> })}
                                        </span>
                                    </div>
                                }
                            }).collect_view()
                        }}
                    </div>
                    {move || (policy_sel.get() == "custom").then(|| view! {
                        <div class="flex flex-col gap-2">
                            <label class="text-sm font-medium">"Confidence threshold"</label>
                            <div class="flex flex-wrap items-center gap-1.5">
                                {[60, 70, 75, 80, 85, 90].into_iter().map(|t| view! {
                                    <button type="button"
                                        class=move || format!("rounded-full px-3 py-1 text-xs font-medium transition-colors {}", if policy_thresh.get() == t { "bg-primary text-white" } else { "lg-inset text-text-muted hover:text-text-main" })
                                        on:click=move |_| set_policy_thresh.set(t)>{t}</button>
                                }).collect_view()}
                            </div>
                            <input type="number" min="0" max="100"
                                class="w-28 rounded-[14px] lg-inset px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                                prop:value=move || policy_thresh.get().to_string()
                                on:input=move |ev| set_policy_thresh.set(event_target_value(&ev).parse().unwrap_or(80)) />
                        </div>
                    })}
                    <div class="flex justify-end gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_policy_open.set(false))>"Cancel"</Btn>
                        <Btn on_click=Callback::new(move |_| {
                            let nm = policy_combo.get();
                            let sel = policy_sel.get();
                            let thr = if sel == "custom" { policy_thresh.get() as f64 / 100.0 } else if sel == "smart" { 0.8 } else { 0.0 };
                            // ponytail: save policy hanya state lokal preview, tidak ada fetch.
                            set_strategies.update(|m| {
                                let e = m.entry(nm.clone()).or_default();
                                e.smart_policy = sel.clone();
                                e.session_sticky = Some(sel != "per-turn");
                                e.threshold = thr;
                            });
                            set_policy_open.set(false);
                        })>"Save Policy"</Btn>
                    </div>
                </div>
            </Modal>

            <ConfirmModal open=Signal::derive(move || !confirm_msg.get().is_empty())
                title=confirm_title
                message=confirm_msg
                confirm_text=confirm_text
                variant=BadgeVariant::Error
                on_close=Callback::new(move |_| {
                    set_confirm_msg.set(String::new());
                    set_delete_id.set(String::new());
                })
                on_confirm=handle_confirm_delete />
        </div>
    }
}
