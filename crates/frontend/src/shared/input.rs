// ponytail: port 1:1 dari src/shared/components/Input.vue. v-model Vue = `value: Signal<String>` + `on_input: Callback<String>`; emit opsional Vue (change/focus/blur/keydown) dipetakan ke callback opsional karena bentuknya murah; atribut liar `$attrs` tidak dipetakan — caller aktifkan via prop yang ada.
use leptos::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

static INPUT_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_input_id() -> String {
    format!("lg-input-{}", INPUT_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Port Input.vue: field teks dengan label, error/hint terhubung aria, ikon kiri,
/// dan tombol clear saat berisi.
///
/// Nilai dibaca dari `value` (signal) dan dilaporkan lewat `on_input` (saat mengetik),
/// `on_change` (saat commit), `on_focus`/`on_blur`/`on_keydown` bila diberikan.
#[component]
pub fn Input(
    /// Nilai field (setara `modelValue` Vue, `v-model`).
    #[prop(into)]
    value: Signal<String>,
    /// Label di atas field.
    #[prop(optional, into)]
    label: Option<String>,
    /// Atribut `type` HTML (`text`, `password`, `email`, `number`, ...).
    #[prop(default = "text".to_string(), into)]
    #[allow(clippy::wrong_self_convention)]
    r#type: String,
    /// Teks placeholder.
    #[prop(optional, into)]
    placeholder: Option<String>,
    /// Pesan error (`role="alert"`, terhubung via `aria-describedby`/`aria-errormessage`).
    #[prop(optional, into)]
    error: Option<String>,
    /// Teks bantuan (disembunyikan saat error, seperti Vue).
    #[prop(optional, into)]
    hint: Option<String>,
    /// Nama ikon Material Symbols di kiri field.
    #[prop(optional, into)]
    icon: Option<String>,
    /// Nonaktifkan field.
    #[prop(default = false)]
    disabled: bool,
    /// Tandai wajib diisi (`*` merah + `aria-required`).
    #[prop(default = false)]
    required: bool,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Kelas Tailwind tambahan untuk elemen `<input>`.
    #[prop(optional, into)]
    input_class: Option<String>,
    /// ID elemen input. Default: dibuat unik per instance (pengganti `useId()` Vue).
    #[prop(optional, into)]
    id: Option<String>,
    /// Dipanggil setiap perubahan nilai (setara emit `update:modelValue` + `input`).
    #[prop(optional, into)]
    on_input: Option<Callback<String>>,
    /// Dipanggil saat nilai di-commit (setara emit `change`).
    #[prop(optional, into)]
    on_change: Option<Callback<String>>,
    /// Dipanggil saat field mendapat fokus (setara emit `focus`).
    #[prop(optional, into)]
    on_focus: Option<Callback<()>>,
    /// Dipanggil saat field kehilangan fokus (setara emit `blur`).
    #[prop(optional, into)]
    on_blur: Option<Callback<()>>,
    /// Dipanggil saat tombol ditekan di field (setara emit `keydown`).
    #[prop(optional, into)]
    on_keydown: Option<Callback<leptos::web_sys::KeyboardEvent>>,
) -> impl IntoView {
    let input_id = id.unwrap_or_else(next_input_id);
    let error_id = format!("{input_id}-error");
    let hint_id = format!("{input_id}-hint");
    let described_by = match (&error, &hint) {
        (Some(_), _) => Some(error_id.clone()),
        (None, Some(_)) => Some(hint_id.clone()),
        (None, None) => None,
    };

    let input_ref = NodeRef::<leptos::html::Input>::new();
    let has_icon = icon.is_some();
    let on_input_click = on_input;
    let on_change_click = on_change;
    let on_focus_click = on_focus;
    let on_blur_click = on_blur;
    let on_keydown_click = on_keydown;
    let clear_click = on_input;

    let wrapper_class = format!(
        "flex flex-col gap-1.5{}",
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default()
    );
    let input_class_base = format!(
        "w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 ease-out disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm{}{}",
        if has_icon { " pl-10" } else { "" },
        input_class.as_deref().map(|c| format!(" {c}")).unwrap_or_default(),
    );
    let error_class = if error.is_some() {
        " ring-1 ring-red-500 focus:ring-2 focus:ring-red-500/40 border-red-500/40"
    } else {
        ""
    };

    view! {
        <div class=wrapper_class>
            {label.map(|l| {
                let required = required;
                view! {
                    <label for=input_id.clone() class="text-sm font-medium text-text-main">
                        {l}
                        {required.then(|| view! { <span class="text-red-500 ml-1">"*"</span> })}
                    </label>
                }
            })}
            <div class="relative">
                {icon.map(|name| {
                    view! {
                        <div class="absolute inset-y-0 left-0 flex items-center pl-3 pointer-events-none text-text-muted">
                            <span class="material-symbols-outlined text-[20px]">{name}</span>
                        </div>
                    }
                })}
                <input
                    node_ref=input_ref
                    id=input_id.clone()
                    r#type=r#type
                    placeholder=placeholder.unwrap_or_default()
                    prop:value=move || value.get()
                    disabled=disabled
                    required=required
                    aria-required=required
                    aria-invalid=error.is_some()
                    aria-describedby=described_by.clone()
                    aria-errormessage=(error.is_some()).then_some(error_id.clone())
                    class=format!("{input_class_base}{error_class}")
                    on:input=move |ev| {
                        if let Some(cb) = on_input_click {
                            cb.run(event_target_value(&ev));
                        }
                    }
                    on:change=move |ev| {
                        if let Some(cb) = on_change_click {
                            cb.run(event_target_value(&ev));
                        }
                    }
                    on:focus=move |_| {
                        if let Some(cb) = on_focus_click {
                            cb.run(());
                        }
                    }
                    on:blur=move |_| {
                        if let Some(cb) = on_blur_click {
                            cb.run(());
                        }
                    }
                    on:keydown=move |ev| {
                        if let Some(cb) = on_keydown_click {
                            cb.run(ev);
                        }
                    }
                />
                {move || {
                    (!disabled && !value.get().is_empty()).then(|| {
                        view! {
                            <button
                                type="button"
                                tabindex="-1"
                                aria-label="Clear"
                                class="absolute inset-y-0 right-0 flex items-center pr-3 text-text-muted transition-colors hover:text-text-main"
                                on:click=move |_| {
                                    if let Some(cb) = clear_click {
                                        cb.run(String::new());
                                    }
                                    if let Some(el) = input_ref.get() {
                                        let _ = el.focus();
                                    }
                                }
                            >
                                <span aria-hidden="true" class="material-symbols-outlined text-[18px]">
                                    "close"
                                </span>
                            </button>
                        }
                    })
                }}
            </div>
            {match error.clone() {
                Some(e) => view! {
                    <p id=error_id.clone() role="alert" class="text-xs text-red-500 flex items-center gap-1">
                        <span aria-hidden="true" class="material-symbols-outlined text-[14px]">"error"</span>
                        {e}
                    </p>
                }
                .into_any(),
                None => match hint.clone() {
                    Some(h) => view! {
                        <p id=hint_id.clone() class="text-xs text-text-muted">{h}</p>
                    }
                    .into_any(),
                    None => ().into_any(),
                },
            }}
        </div>
    }
}
