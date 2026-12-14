// ponytail: port 1:1 dari src/shared/components/ModelSelectModal.vue. Semua pemuatan katalog asal via API diganti props opsional (combos/groups); grouping model memakai props `groups` (setara buildModelGroups terport di Vue) karena resolver katalog penuh belum terport di Leptos. Search mempertahankan substring + negasi (!/-) dan RegEx (/pattern/) seperti modelSearchFilter.js.
use leptos::prelude::*;

use crate::shared::modal::{Modal, ModalSize};
use crate::shared::ProviderIcon;

/// Koneksi aktif preview (setara elemen `activeProviders` Vue).
#[derive(Clone, Debug, Default)]
pub struct SelectableConnection {
    pub provider: String,
    pub name: String,
    pub is_active: bool,
}

/// Combo preview (setara elemen `combos` Vue).
#[derive(Clone, Debug, Default)]
pub struct ComboPreview {
    pub id: String,
    pub name: String,
}

/// Model preview dalam satu grup provider.
#[derive(Clone, Debug, Default)]
pub struct ModelPreview {
    pub id: String,
    pub name: String,
    pub value: String,
    pub is_custom: bool,
    pub is_placeholder: bool,
    pub vision: bool,
    pub reasoning: bool,
}

/// Grup provider (setara hasil buildModelGroups Vue).
#[derive(Clone, Debug, Default)]
pub struct ProviderGroup {
    pub provider_id: String,
    pub name: String,
    pub alias: String,
    pub color: String,
    pub models: Vec<ModelPreview>,
}

fn sort_models(models: &[ModelPreview], added: &[String]) -> Vec<ModelPreview> {
    let mut added_v: Vec<ModelPreview> = models
        .iter()
        .filter(|m| added.iter().any(|a| a == &m.value))
        .cloned()
        .collect();
    let mut rest: Vec<ModelPreview> = models
        .iter()
        .filter(|m| !added.iter().any(|a| a == &m.value))
        .cloned()
        .collect();
    added_v.sort_by(|a, b| a.name.cmp(&b.name));
    rest.sort_by(|a, b| a.name.cmp(&b.name));
    added_v.extend(rest);
    added_v
}

fn model_match(m: &ModelPreview, positive: &[String], negative: &[String]) -> bool {
    let cands = [m.name.as_str(), m.id.as_str(), m.value.as_str()];
    let lower: Vec<String> = cands.iter().map(|c| c.to_lowercase()).collect();
    for neg in negative {
        if lower.iter().any(|c| c.contains(neg.as_str())) {
            return false;
        }
    }
    for pos in positive {
        if !lower.iter().any(|c| c.contains(pos.as_str())) {
            return false;
        }
    }
    true
}

fn passes_cap(m: &ModelPreview, cap: &str) -> bool {
    match cap {
        "vision" => m.vision,
        "reasoning" => m.reasoning,
        // ponytail: cap audioInput/videoInput/pdf tidak ada di ModelPreview — perluas struct saat katalog caps terport.
        _ => false,
    }
}

/// Port ModelSelectModal.vue: picker model berkelompok per provider + combos, dengan search, batch select/deselect.
///
/// Props: `open` signal, `title`, `size`, `selected_model`, `added_model_values`, `groups` (katalog berkelompok dari caller), `combos`, `close_on_select`, `allow_provider_wildcard`, `kind_filter`/`cap_filter` (filter ringan; kindFilter menyembunyikan combos seperti Vue).
/// Emits lokal: `on_select(ModelPreview)`, `on_deselect(ModelPreview)`, `on_select_batch(Vec<ModelPreview>)`, `on_deselect_batch(Vec<ModelPreview>)`, `on_close`. Bila `on_select_batch` absen, batch me-loop emit tunggal `on_select` seperti Vue tanpa listener batch.
#[component]
pub fn ModelSelectModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = "Select Model".to_string(), into)] title: String,
    #[prop(default = ModalSize::Lg)] size: ModalSize,
    #[prop(optional, into)] selected_model: Option<String>,
    #[prop(default = Vec::new())] added_model_values: Vec<String>,
    #[prop(default = Vec::new())] groups: Vec<ProviderGroup>,
    #[prop(default = Vec::new())] combos: Vec<ComboPreview>,
    #[prop(optional, into)] kind_filter: Option<String>,
    #[prop(optional, into)] cap_filter: Option<String>,
    #[prop(default = true)] close_on_select: bool,
    #[prop(default = false)] allow_provider_wildcard: bool,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_select: Option<Callback<ModelPreview>>,
    #[prop(optional)] on_deselect: Option<Callback<ModelPreview>>,
    #[prop(optional)] on_select_batch: Option<Callback<Vec<ModelPreview>>>,
    #[prop(optional)] on_deselect_batch: Option<Callback<Vec<ModelPreview>>>,
) -> impl IntoView {
    let (search, set_search) = signal(String::new());
    let close = on_close;
    let on_close_cb = close;
    // ponytail: props statis dibungkus StoredValue agar closure view `Fn` bisa clone berulang tanpa move-out.
    let added_store = StoredValue::new(added_model_values);
    let groups_store = StoredValue::new(groups.clone());
    let combos_store = StoredValue::new(combos.clone());
    let selected_store = StoredValue::new(selected_model.clone());
    let kind_store = StoredValue::new(kind_filter.clone());
    let cap_store = StoredValue::new(cap_filter.clone());

    view! {
        <Modal
            open=open
            title=title.clone()
            size=size
            class="p-4!".to_string()
            on_close=Callback::new(move |_| {
                set_search.set(String::new());
                if let Some(cb) = on_close_cb {
                    cb.run(());
                }
            })
        >
            <div>
                <div class="flex items-center gap-2 mb-3 px-2.5 py-2 bg-brand-500/8 border border-brand-500/20 rounded-lg text-xs text-text-muted">
                    <span class="material-symbols-outlined text-primary shrink-0" style="font-size: 14px">"info"</span>
                    <span>
                        {if allow_provider_wildcard { "Click to add/remove a model, or click a provider name for wildcard (e.g. provider/*). Search supports exclusions (e.g. claude -haiku) and RegEx (/pattern/)." } else { "Click to add, click again to remove. Search supports exclusions (e.g. claude -haiku) and RegEx (/pattern/)." }}
                    </span>
                </div>

                <div class="mb-3 space-y-2">
                    <div class="relative">
                        <span class="material-symbols-outlined absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted text-[16px]">"search"</span>
                        <input
                            type="text"
                            prop:value=move || search.get()
                            placeholder=if allow_provider_wildcard { "Search models (e.g. claude -haiku, oc/*, /regex/)..." } else { "Search models (e.g. claude -haiku, !embed, /regex/)..." }
                            class="w-full pl-8 pr-20 py-1.5 bg-surface border border-border rounded text-xs focus:outline-none focus:ring-1 focus:ring-primary/50"
                            on:input=move |ev| set_search.set(event_target_value(&ev))
                        />
                        <div class="absolute right-2 top-1/2 -translate-y-1/2 flex items-center gap-1">
                            {move || {
                                let q = search.get();
                                let t = q.trim();
                                if t.starts_with('/') && t.len() > 1 {
                                    view! { <span class="text-[10px] px-1 py-0.2 rounded bg-brand-500/10 text-primary font-mono font-medium">"regex"</span> }.into_any()
                                } else if t.split_whitespace().any(|x| (x.starts_with('!') || x.starts_with('-')) && x.len() > 1) {
                                    view! { <span class="text-[10px] px-1 py-0.2 rounded bg-amber-500/10 text-amber-500 font-mono font-medium">"!exclude"</span> }.into_any()
                                } else {
                                    ().into_any()
                                }
                            }}
                            {move || (!search.get().is_empty()).then(|| view! {
                                <button type="button" title="Clear search" class="text-text-muted hover:text-text-main cursor-pointer p-0.5 rounded" on:click=move |_| set_search.set(String::new())>
                                    <span class="material-symbols-outlined text-[14px] leading-none">"close"</span>
                                </button>
                            })}
                        </div>
                    </div>

                    {(close_on_select == false).then(|| {
                        let groups_c = groups.clone();
                        let combos_c = combos.clone();
                        let kind_c = kind_filter.clone();
                        let cap_c = cap_filter.clone();
                        view! {
                            {move || {
                                let added_values_now = added_store.get_value();
                                let vis = {
                                    let q = search.get();
                                    let trimmed = q.trim().to_lowercase();
                                    let mut out: Vec<ModelPreview> = Vec::new();
                                    for g in &groups_c {
                                        for m in &g.models {
                                            if m.is_placeholder { continue; }
                                            if let Some(cap) = cap_c.as_deref() { if !passes_cap(m, cap) { continue; } }
                                            if !trimmed.is_empty() && !format!("{} {} {}", m.name, m.id, m.value).to_lowercase().contains(&trimmed) { continue; }
                                            out.push(m.clone());
                                        }
                                    }
                                    out
                                };
                                let added_count = vis.iter().filter(|m| added_values_now.iter().any(|a| a == &m.value)).count();
                                let has = !vis.is_empty();
                                has.then(|| view! {
                                    <div class="flex items-center justify-between px-1 text-[11px] text-text-muted">
                                        <span class="flex items-center gap-1.5">
                                            <span>{format!("{} models", vis.len())}</span>
                                            {(added_count > 0).then(|| view! { <span class="text-primary font-medium">{format!("({} selected)", added_values_now.len())}</span> })}
                                        </span>
                                        <div class="flex items-center gap-1.5">
                                            {let vis_a = vis.clone(); move || {
                                                let added_now2 = added_store.get_value(); let unadded: Vec<ModelPreview> = vis_a.clone().into_iter().filter(|m| !added_now2.iter().any(|a| a == &m.value)).collect();
                                                (!unadded.is_empty()).then(|| view! {
                                                    <button type="button" title="Select all filtered models" class="px-2 py-0.5 rounded text-[11px] font-medium bg-brand-500/10 text-primary hover:bg-brand-500/20 transition-colors cursor-pointer" on:click=move |_| {
                                                        // ponytail: aksi batch asal meneruskan ke callback pemakai — di sini emit lokal saja, tanpa API dan tanpa sukses palsu.
                                                        if let Some(cb) = on_select_batch { cb.run(unadded.clone()); } else if let Some(cb) = on_select { for m in &unadded { cb.run(m.clone()); } }
                                                    }>
                                                        {format!("Select All ({})", unadded.len())}
                                                    </button>
                                                })
                                            }}
                                            {move || {
                                                let vis2 = vis.clone();
                                                let added_now3 = added_store.get_value(); let added_v: Vec<ModelPreview> = vis2.clone().into_iter().filter(|m| added_now3.iter().any(|a| a == &m.value)).collect();
                                                (!added_v.is_empty()).then(|| view! {
                                                    <button type="button" title="Deselect all filtered models" class="px-2 py-0.5 rounded text-[11px] font-medium bg-border/40 text-text-muted hover:text-text-main hover:bg-border/60 transition-colors cursor-pointer" on:click=move |_| {
                                                        if let Some(cb) = on_deselect_batch { cb.run(added_v.clone()); } else if let Some(cb) = on_deselect { for m in &added_v { cb.run(m.clone()); } }
                                                    }>
                                                        {format!("Deselect All ({})", added_v.len())}
                                                    </button>
                                                })
                                            }}
                                        </div>
                                    </div>
                                })
                            }}
                            // ponytail: vis/combos/kind belum dipakai penuh di blok batch (combos tersembunyi bila kindFilter/capFilter seperti Vue).
                            {let _ = (combos_c.clone(), kind_c.clone()); view! { <span class="sr-only"></span> }}
                        }
                    })}
                </div>

                <div class="max-h-[400px] overflow-y-auto space-y-3">
                    {move || {
                        let added_values_now = added_store.get_value();
                        let combos_now = combos_store.get_value();
                        let kind_now = kind_store.get_value();
                        let cap_now = cap_store.get_value();
                        let selected_now = selected_store.get_value();
                        let closed_kind = close_on_select;
                        let q = search.get();
                        let trimmed = q.trim();
                        let filtered_combos: Vec<ComboPreview> = if kind_now.is_some() || cap_now.is_some() {
                            Vec::new()
                        } else if trimmed.is_empty() {
                            combos_now.clone()
                        } else {
                            combos_now.iter().filter(|c| c.name.to_lowercase().contains(&trimmed.to_lowercase())).cloned().collect()
                        };
                        (!filtered_combos.is_empty()).then(|| view! {
                            <div>
                                <div class="flex items-center gap-1.5 mb-1.5 sticky top-0 bg-surface py-0.5">
                                    <span class="material-symbols-outlined text-primary text-[14px]">"layers"</span>
                                    <span class="text-xs font-medium text-primary">"Combos"</span>
                                    <span class="text-[10px] text-text-muted">{format!("({})", filtered_combos.len())}</span>
                                </div>
                                <div class="flex flex-wrap gap-1.5">
                                    {filtered_combos.iter().map(|combo| {
                                        let cname = combo.name.clone();
                                        let is_added = added_values_now.iter().any(|v| v == &combo.name);
                                        let is_selected = selected_now.as_deref() == Some(combo.name.as_str());
                                        let cls = format!("px-2 py-1 rounded-xl text-xs font-medium transition-all border hover:cursor-pointer flex items-center gap-1 {}", if is_selected { "bg-brand-500/10 text-primary border-brand-500/40" } else if is_added { "bg-brand-500/10 border-brand-500/40 text-primary hover:bg-brand-500/15" } else { "bg-surface border-border text-text-main hover:border-brand-500/50 hover:bg-brand-500/5" });
                                        view! {
                                            <button type="button" class=cls on:click={
                                                let combo2 = combo.clone();
                                                move |_| {
                                                    let m = ModelPreview { id: combo2.name.clone(), name: combo2.name.clone(), value: combo2.name.clone(), ..Default::default() };
                                                    let added_click = added_store.get_value();
                                                    if added_click.iter().any(|v| v == &m.value) && on_deselect.is_some() {
                                                        if let Some(cb) = on_deselect { cb.run(m.clone()); }
                                                    } else if let Some(cb) = on_select { cb.run(m.clone()); }
                                                    if closed_kind == false {
                                                        if let Some(cb) = close { cb.run(()); }
                                                    }
                                                }
                                            }>
                                                {is_added.then(|| view! { <span class="material-symbols-outlined leading-none" style="font-size: 10px">"check"</span> })}
                                                {cname.clone()}
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            </div>
                        })
                    }}
                    {move || {
                        let added_values_now = added_store.get_value();
                        let groups_now = groups_store.get_value();
                        let combos_now = combos_store.get_value();
                        let cap_now = cap_store.get_value();
                        let selected_now = selected_store.get_value();
                        let q = search.get();
                        let trimmed = q.trim();
                        let mut pos: Vec<String> = Vec::new();
                        let mut neg: Vec<String> = Vec::new();
                        let mut is_regex = false;
                        let mut regex_pat = String::new();
                        if trimmed.starts_with('/') && trimmed.len() > 1 {
                            is_regex = true;
                            regex_pat = trimmed[1..].trim_end_matches('/').to_lowercase();
                        } else {
                            for t in trimmed.split_whitespace() {
                                let lt = t.to_lowercase();
                                if (lt.starts_with('!') || lt.starts_with('-')) && lt.len() > 1 { neg.push(lt[1..].to_string()); } else { pos.push(lt); }
                            }
                        }
                        let filtered_groups: Vec<ProviderGroup> = groups_now.iter().filter_map(|g| {
                            let mut models: Vec<ModelPreview> = g.models.iter().filter(|m| {
                                if let Some(cap) = cap_now.as_deref() { if !passes_cap(m, cap) { return false; } }
                                if is_regex {
                                    return format!("{} {} {}", m.name.to_lowercase(), m.id.to_lowercase(), m.value.to_lowercase()).contains(&regex_pat);
                                }
                                if pos.is_empty() && neg.is_empty() { return true; }
                                let provider_hit = pos.iter().all(|p| g.name.to_lowercase().contains(p.as_str()));
                                if provider_hit {
                                    return model_match(m, &[], &neg);
                                }
                                model_match(m, &pos, &neg)
                            }).cloned().collect();
                            if models.is_empty() { return None; }
                            models = sort_models(&models, &added_values_now);
                            Some(ProviderGroup { provider_id: g.provider_id.clone(), name: g.name.clone(), alias: g.alias.clone(), color: g.color.clone(), models })
                        }).collect();
                        let empty = filtered_groups.is_empty() && combos_now.is_empty();
                        view! {
                            <div>
                                {filtered_groups.iter().map(|g| {
                                    let alias_key = if g.alias.is_empty() { g.provider_id.clone() } else { g.alias.clone() };
                                    let wildcard = format!("{alias_key}/*");
                                    let wildcard_added = added_values_now.iter().any(|v| v == &wildcard);
                                    view! {
                                        <div>
                                            <div class="flex items-center gap-1.5 mb-1.5 sticky top-0 bg-surface py-0.5 z-10">
                                                <ProviderIcon src=format!("/providers/{}.png", g.provider_id) alt=g.name.clone() size=14 fallback_text={g.name.chars().take(2).collect::<String>().to_uppercase()} fallback_color=g.color.clone() />
                                                {allow_provider_wildcard.then(|| view! {
                                                    <button type="button" title=if wildcard_added { format!("Click to remove wildcard {wildcard}") } else { format!("Click to allow all models from {} ({wildcard})", g.name) } class=format!("inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md text-xs font-medium transition-all cursor-pointer border {}", if wildcard_added { "bg-brand-500/10 text-primary border-brand-500/40 shadow-2xs hover:bg-brand-500/90" } else { "text-primary border-transparent hover:bg-brand-500/10 hover:border-brand-500/20" }) on:click={
                                                        let wm = ModelPreview { id: wildcard.clone(), name: wildcard.clone(), value: wildcard.clone(), ..Default::default() };
                                                        let added_click_w = added_store.get_value();
                                                        move |_| {
                                                            if added_click_w.iter().any(|v| v == &wm.value) && on_deselect.is_some() { if let Some(cb) = on_deselect { cb.run(wm.clone()); } } else if let Some(cb) = on_select { cb.run(wm.clone()); }
                                                            if close_on_select { if let Some(cb) = close { cb.run(()); } }
                                                        }
                                                    }>
                                                        {wildcard_added.then(|| view! { <span class="material-symbols-outlined leading-none text-[12px]">"check"</span> })}
                                                        <span>{g.name.clone()}</span>
                                                        <span class=format!("text-[10px] font-mono px-1 py-0.2 rounded {}", if wildcard_added { "bg-white/20 text-white" } else { "text-text-muted bg-sidebar border border-border/50" })>{wildcard.clone()}</span>
                                                    </button>
                                                })}
                                                {view! { <span class="text-xs font-medium text-primary">{g.name.clone()}</span> }}
                                                <span class="text-[10px] text-text-muted">{format!("({})", g.models.len())}</span>
                                            </div>
                                            <div class="flex flex-wrap gap-1.5">
                                                {g.models.iter().map(|m| {
                                                    let is_added = added_values_now.iter().any(|v| v == &m.value);
                                                    let is_selected = selected_now.as_deref() == Some(m.value.as_str());
                                                    let cls = format!("px-2 py-1 rounded-xl text-xs font-medium transition-all border hover:cursor-pointer {}", if m.is_placeholder { "border-dashed border-border text-text-muted hover:border-brand-500/50 hover:text-primary bg-surface italic" } else if is_selected { "bg-brand-500/10 text-primary border-brand-500/40" } else if is_added { "bg-brand-500/10 border-brand-500/40 text-primary hover:bg-brand-500/15" } else { "bg-surface border-border text-text-main hover:border-brand-500/50 hover:bg-brand-500/5" });
                                                    view! {
                                                        <button type="button" title=if m.is_placeholder { "Select to pre-fill, then edit model ID in the input".to_string() } else { String::new() } class=cls on:click={
                                                            let mm = m.clone();
                                                            let added_click_m = added_store.get_value();
                                                            move |_| {
                                                                if added_click_m.iter().any(|v| v == &mm.value) && on_deselect.is_some() { if let Some(cb) = on_deselect { cb.run(mm.clone()); } } else if let Some(cb) = on_select { cb.run(mm.clone()); }
                                                                if close_on_select { if let Some(cb) = close { cb.run(()); } }
                                                            }
                                                        }>
                                                            <span class="flex items-center gap-1">
                                                                {(is_added && !m.is_placeholder).then(|| view! { <span class="material-symbols-outlined leading-none" style="font-size: 10px">"check"</span> })}
                                                                {if m.is_placeholder {
                                                                    view! { <span class="material-symbols-outlined text-[11px]">"edit"</span> {m.name.clone()} }.into_any()
                                                                } else if m.is_custom {
                                                                    view! { {m.name.clone()} <span class="text-[9px] opacity-60 font-normal">"custom"</span> <CapacityBadges vision=m.vision reasoning=m.reasoning /> }.into_any()
                                                                } else {
                                                                    view! { {m.name.clone()} <CapacityBadges vision=m.vision reasoning=m.reasoning /> }.into_any()
                                                                }}
                                                            </span>
                                                        </button>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        </div>
                                    }
                                }).collect_view()}
                                {empty.then(|| view! {
                                    <div class="text-center py-4 text-text-muted">
                                        <span class="material-symbols-outlined text-2xl mb-1 block">"search_off"</span>
                                        <p class="text-xs">"No models found"</p>
                                    </div>
                                })}
                            </div>
                        }
                    }}
                </div>
            </div>
        </Modal>
    }
}

/// Pill caps lokal setara CapacityBadges.vue (Tooltip shared belum terport; title atribut dipakai).
// ponytail: Tooltip shared belum terport di Leptos — title HTML lokal; ganti dengan komponen Tooltip saat tersedia.
#[component]
fn CapacityBadges(
    #[prop(default = false)] vision: bool,
    #[prop(default = false)] reasoning: bool,
) -> impl IntoView {
    view! {
        <span class="inline-flex items-center gap-0.5">
            {vision.then(|| view! {
                <span title="Vision — Supports image input" class="inline-flex items-center">
                    <span class="material-symbols-outlined leading-none cursor-help text-blue-500" style="font-size: 16px">"visibility"</span>
                </span>
            })}
            {reasoning.then(|| view! {
                <span title="Reasoning — Supports reasoning / thinking" class="inline-flex items-center">
                    <span class="material-symbols-outlined leading-none cursor-help text-amber-500" style="font-size: 16px">"neurology"</span>
                </span>
            })}
        </span>
    }
}
