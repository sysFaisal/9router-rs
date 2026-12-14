// ponytail: port 1:1 dari src/shared/components/ComboFormModal.vue dan AddCustomEmbeddingModal.vue. Alias model asal dimuat dari API — di mode statis hanya dari prop `model_aliases`/`preview_models`. Save asal meneruskan pilihan ke callback pemakai — dipertahankan sebagai emit `save` lokal; Save/Create embedding asal menyimpan via API — dibuat disabled/no-op. ModelItem asal dirender inline (state edit per indeks) agar tidak perlu file komponen terpisah.
use leptos::prelude::*;

use crate::shared::modal::{Modal, ModalSize};
use crate::shared::{Button, ButtonSize, ButtonVariant, Input};

/// Payload save combo (setara argumen emit `save` Vue).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComboFormSave {
    pub name: String,
    pub models: Vec<String>,
}

/// Preview node custom embedding (setara `node` Vue).
#[derive(Clone, Debug, Default)]
pub struct CustomEmbeddingNode {
    pub name: String,
    pub prefix: String,
    pub base_url: String,
}

const VALID_NAME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-";

fn valid_combo_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| VALID_NAME_CHARS.contains(c))
}

/// Port ComboFormModal.vue: form create/edit combo (nama berprefix opsional + daftar model terurut dengan edit inline).
///
/// Props: `open` signal, `combo_name`/`combo_models` awal (setara `combo`), `force_prefix`, `title`, `model_picker: Option<ViewFn>` slot pemanggil untuk ModelSelectModal, `on_close`, `on_save(ComboFormSave)`.
/// Emit lokal: `on_save` setelah validasi nama (tanpa jaringan).
#[component]
pub fn ComboFormModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional, into)] combo_name: Option<String>,
    #[prop(default = Vec::new())] combo_models: Vec<String>,
    #[prop(default = String::new(), into)] force_prefix: String,
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] model_picker: Option<ViewFn>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_save: Option<Callback<ComboFormSave>>,
) -> impl IntoView {
    let is_edit = combo_name.is_some();
    let initial_name = combo_name.clone().unwrap_or_default();
    let stripped = if !force_prefix.is_empty() && initial_name.starts_with(&force_prefix) {
        initial_name[force_prefix.len()..].to_string()
    } else {
        initial_name
    };
    let (name, set_name) = signal(stripped);
    let (models, set_models) = signal(combo_models.clone());
    let (name_error, set_name_error) = signal(Option::<String>::None);
    let (editing_idx, set_editing_idx) = signal(Option::<usize>::None);
    let (draft, set_draft) = signal(String::new());
    let close = on_close;
    let save = on_save;
    let modal_title = title.unwrap_or_else(|| {
        if is_edit {
            "Edit Combo".to_string()
        } else {
            "Create Combo".to_string()
        }
    });
    let prefix_for_save = force_prefix.clone();
    let force_prefix_store = StoredValue::new(force_prefix.clone());
    let validate_prefix = force_prefix.clone();

    // ponytail: closure validasi dibungkus StoredValue agar modal children `Fn` bisa memanggil berulang tanpa move-out.
    let validate = StoredValue::new(move |value: &str| -> bool {
        if value.trim().is_empty() {
            set_name_error.set(Some("Name is required".to_string()));
            return false;
        }
        let full = format!("{}{}", validate_prefix, value);
        if !valid_combo_name(&full) {
            set_name_error.set(Some(
                "Only letters, numbers, -, _ and . allowed".to_string(),
            ));
            return false;
        }
        set_name_error.set(None);
        true
    });

    view! {
        <Modal
            open=open
            title=modal_title
            size=ModalSize::Md
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-3">
                <div>
                    {(!force_prefix.is_empty()).then(|| view! {
                        <div>
                            <label class="text-sm font-medium mb-1 block">"Combo Name"</label>
                            <div class="flex items-stretch">
                                <span class="inline-flex items-center px-2 rounded-l border border-r-0 border-black/10 dark:border-white/10 bg-black/[0.04] dark:bg-white/[0.04] text-text-muted font-mono text-sm">{force_prefix.clone()}</span>
                                <input
                                    prop:value=move || name.get()
                                    placeholder="my-combo"
                                    class="flex-1 min-w-0 rounded-r border border-black/10 dark:border-white/10 bg-white dark:bg-black/20 px-2 py-1.5 font-mono text-sm outline-none focus:border-primary"
                                    on:input=move |ev| {
                                        let fp = force_prefix_store.get_value();
                                        let mut v = event_target_value(&ev);
                                        if !fp.is_empty() && v.starts_with(&fp) {
                                            v = v[fp.len()..].to_string();
                                        }
                                        set_name.set(v.clone());
                                        if !v.is_empty() { let _ = validate.with_value(|f| f(&v)); } else { set_name_error.set(None); }
                                    }
                                />
                            </div>
                            {move || name_error.get().map(|e| view! { <p class="text-[11px] text-red-500 mt-0.5">{e}</p> })}
                        </div>
                    })}
                    {force_prefix.is_empty().then(|| view! {
                        <Input
                            value=name
                            label="Combo Name".to_string()
                            placeholder="my-combo".to_string()
                            error=name_error.get().unwrap_or_default()
                            on_input=Callback::new(move |v: String| {
                                let fp = force_prefix_store.get_value();
                                let mut next = v;
                                if !fp.is_empty() && next.starts_with(&fp) {
                                    next = next[fp.len()..].to_string();
                                }
                                set_name.set(next.clone());
                                if !next.is_empty() { let _ = validate.with_value(|f| f(&next)); } else { set_name_error.set(None); }
                            })
                        />
                    })}
                    <p class="text-[10px] text-text-muted mt-0.5">
                        {(!force_prefix.is_empty()).then(|| view! { <span>{format!("Auto-prefixed with \"{}\". ", force_prefix)}</span> })}
                        "Only letters, numbers, -, _ and . allowed"
                    </p>
                </div>

                <div>
                    <label class="text-sm font-medium mb-1.5 block">"Models"</label>
                    {move || (models.get().is_empty()).then(|| view! {
                        <div class="text-center py-4 border border-dashed border-black/10 dark:border-white/10 rounded-lg bg-black/[0.01] dark:bg-white/[0.01]">
                            <span class="material-symbols-outlined text-text-muted text-xl mb-1">"layers"</span>
                            <p class="text-xs text-text-muted">"No models added yet"</p>
                        </div>
                    })}
                    {move || (!models.get().is_empty()).then(|| view! {
                        <div class="flex max-h-[55vh] min-w-0 flex-col gap-1 overflow-y-auto sm:max-h-[350px]">
                            {models.get().into_iter().enumerate().map(|(index, model)| {
                                let model_clone = model.clone();
                                let model_clone_blur = model_clone.clone();
                                let model_clone_key = model_clone.clone();
                                let model_clone_esc = model_clone.clone();
                                view! {
                                    <div class="group flex min-w-0 items-center gap-1.5 rounded-md bg-black/[0.02] px-2 py-1 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/5">
                                        <span class="text-[10px] font-medium text-text-muted w-3 text-center shrink-0">{index + 1}</span>
                                        {move || {
                                            let mc_blur = model_clone.clone();
                                            let mc_key = model_clone.clone();
                                            let mc_esc = model_clone.clone();
                                            (editing_idx.get() == Some(index)).then(move || view! {
                                                <input
                                                    prop:value=move || draft.get()
                                                    autofocus=true
                                                    class="min-w-0 flex-1 rounded border border-brand-500/40 bg-white px-1.5 py-0.5 font-mono text-xs text-text-main outline-none dark:bg-black/20"
                                                    on:input=move |ev| set_draft.set(event_target_value(&ev))
                                                    on:blur=move |_| {
                                                        let trimmed = draft.get().trim().to_string();
                                                        if !trimmed.is_empty() && trimmed != mc_blur {
                                                            set_models.update(|ms| if index < ms.len() { ms[index] = trimmed.clone(); });
                                                        }
                                                        set_editing_idx.set(None);
                                                    }
                                                    on:keydown=move |ev| {
                                                        if ev.key() == "Enter" {
                                                            let trimmed = draft.get().trim().to_string();
                                                            if !trimmed.is_empty() && trimmed != mc_key {
                                                                set_models.update(|ms| if index < ms.len() { ms[index] = trimmed.clone(); });
                                                            }
                                                            set_editing_idx.set(None);
                                                        } else if ev.key() == "Escape" {
                                                            set_draft.set(mc_esc.clone());
                                                            set_editing_idx.set(None);
                                                        }
                                                    }
                                                />
                                            })
                                        }}
                                        {move || (editing_idx.get() != Some(index)).then(|| view! {
                                            <div
                                                class="min-w-0 flex-1 cursor-text truncate rounded px-1.5 py-0.5 font-mono text-xs text-text-main hover:bg-black/5 dark:hover:bg-white/5"
                                                title="Click to edit"
                                                on:click={
                                                    let m2 = model.clone();
                                                    move |_| { set_draft.set(m2.clone()); set_editing_idx.set(Some(index)); }
                                                }
                                            >{model.clone()}</div>
                                        })}
                                        <div class="flex shrink-0 items-center gap-0.5">
                                            <button
                                                type="button"
                                                disabled=index == 0
                                                title="Move up"
                                                class=if index == 0 { "p-0.5 rounded text-text-muted/20 cursor-not-allowed" } else { "p-0.5 rounded text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" }
                                                on:click=move |_| {
                                                    if index > 0 {
                                                        set_models.update(|ms| { if index < ms.len() { ms.swap(index - 1, index); } });
                                                    }
                                                }
                                            >
                                                <span class="material-symbols-outlined text-[12px]">"arrow_upward"</span>
                                            </button>
                                            <button
                                                type="button"
                                                disabled=index + 1 >= models.get_untracked().len()
                                                title="Move down"
                                                class=if index + 1 >= models.get_untracked().len() { "p-0.5 rounded text-text-muted/20 cursor-not-allowed" } else { "p-0.5 rounded text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5" }
                                                on:click=move |_| {
                                                    set_models.update(|ms| { if index + 1 < ms.len() { ms.swap(index, index + 1); } });
                                                }
                                            >
                                                <span class="material-symbols-outlined text-[12px]">"arrow_downward"</span>
                                            </button>
                                        </div>
                                        <button
                                            type="button"
                                            title="Remove"
                                            class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 transition-all"
                                            on:click=move |_| set_models.update(|ms| { if index < ms.len() { ms.remove(index); } })
                                        >
                                            <span class="material-symbols-outlined text-[12px]">"close"</span>
                                        </button>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    })}
                    // ponytail: pemicu Add Model disabled/no-op — ModelSelectModal sudah terport tetapi pemilihannya opsional lewat slot `model_picker` dari pemanggil; hubungkan onSelect/onDeselect/batch bila slot diisi.
                    <button
                        type="button"
                        disabled=true
                        class="w-full mt-2 py-2 border border-dashed border-black/10 dark:border-white/10 rounded-lg text-xs text-primary font-medium flex items-center justify-center gap-1 disabled:opacity-50 disabled:cursor-not-allowed"
                    >
                        <span class="material-symbols-outlined text-[16px]">"add"</span>
                        "Add Model"
                    </button>
                    {model_picker.map(|f| f.run())}
                </div>

                <div class="flex flex-col gap-2 pt-1 sm:flex-row">
                    <Button variant=ButtonVariant::Ghost full_width=true size=ButtonSize::Sm onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                    <Button
                        full_width=true
                        size=ButtonSize::Sm
                        disabled=name.get().trim().is_empty() || name_error.get().is_some()
                        onclick=Callback::new(move |_| {
                            // ponytail: Save asal meneruskan pilihan ke callback pemakai (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `save` lokal; pemakai statis tidak menyimpan apa pun.
                            if validate.with_value(|f| f(&name.get())) {
                                if let Some(cb) = save {
                                    cb.run(ComboFormSave { name: format!("{}{}", prefix_for_save, name.get().trim()), models: models.get() });
                                }
                            }
                        })
                    >{if is_edit { "Save" } else { "Create" }}</Button>
                </div>
            </div>
        </Modal>
    }
}

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// Port AddCustomEmbeddingModal.vue: form tambah/edit custom embedding provider (dual-mode).
///
/// Props: `open` signal, `node: Option<CustomEmbeddingNode>` (None = mode tambah), `on_close`, `on_created`/`on_saved` (tidak terpanggil di mode statis).
// ponytail: submit/validate asal memanggil API penyimpanan/validasi — dibuat disabled/no-op; handler tidak menyimpan apa pun dan tidak menampilkan hasil validasi palsu. API key hanya state lokal form, tidak disimpan/dikirim.
#[component]
pub fn AddCustomEmbeddingModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] node: Option<CustomEmbeddingNode>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_created: Option<Callback<()>>,
    #[prop(optional)] on_saved: Option<Callback<()>>,
) -> impl IntoView {
    let _ = (on_created, on_saved);
    let is_edit = node.is_some();
    let init = node.clone().unwrap_or_default();
    let (name, set_name) = signal(init.name.clone());
    let (prefix, set_prefix) = signal(init.prefix.clone());
    let (base_url, set_base_url) = signal(if init.base_url.is_empty() {
        DEFAULT_BASE_URL.to_string()
    } else {
        init.base_url.clone()
    });
    let (check_key, set_check_key) = signal(String::new());
    let (check_model, set_check_model) = signal(String::new());
    let close = on_close;

    view! {
        <Modal
            open=open
            title=(if is_edit { "Edit Custom Embedding" } else { "Add Custom Embedding" }).to_string()
            size=ModalSize::Md
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                <Input value=name label="Name".to_string() placeholder="Voyage AI".to_string() hint="Required. A friendly label for this embedding provider.".to_string() on_input=Callback::new(move |v: String| set_name.set(v)) />
                <Input value=prefix label="Prefix".to_string() placeholder="voyage".to_string() hint="Required. Used as the provider prefix for model IDs (e.g. voyage/voyage-3).".to_string() on_input=Callback::new(move |v: String| set_prefix.set(v)) />
                <Input value=base_url label="Base URL".to_string() placeholder="https://api.voyageai.com/v1".to_string() hint="Most embedding APIs are OpenAI-compatible: Voyage, Cohere, Jina, Mistral, Together...".to_string() on_input=Callback::new(move |v: String| set_base_url.set(v)) />
                <Input value=check_key label="API Key (for Check)".to_string() r#type="password".to_string() on_input=Callback::new(move |v: String| set_check_key.set(v)) />
                <Input value=check_model label="Model ID (for Check)".to_string() placeholder="e.g. voyage-3, embed-english-v3.0, text-embedding-3-small".to_string() hint="Required for validation. Will send a test embeddings request.".to_string() on_input=Callback::new(move |v: String| set_check_model.set(v)) />
                <div class="flex items-center gap-3">
                    // ponytail: Check asal memvalidasi API key ke server; static preview -> disabled no-op.
                    <Button disabled=true variant=ButtonVariant::Secondary>"Check"</Button>
                </div>
                <div class="flex gap-2">
                    // ponytail: Save/Create asal menyimpan node via API; static preview -> disabled no-op, tidak ada sukses palsu.
                    <Button full_width=true disabled=true>{if is_edit { "Save" } else { "Create" }}</Button>
                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                </div>
            </div>
        </Modal>
    }
}
