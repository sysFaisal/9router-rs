// ponytail: port 1:1 dari src/shared/components/Select.vue. v-model Vue (`modelValue`/`value`) = `value: Signal<String>` + `on_change: Callback<String>` (kontrol lokal murni, komponen tidak menulis signal sendiri); emit `input` Vue (event) dipetakan ke `on_input: Callback<String>` berisi nilai string. Nilai selalu `String` (Vue juga menerima Number/Boolean; caller mengonversi). Atribut liar `$attrs` tidak dipetakan — caller aktifkan via prop yang ada.
use leptos::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

static SELECT_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_select_id() -> String {
    format!("lg-select-{}", SELECT_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Opsi Select, setara objek `{value,label}` di Select.vue; primitif Vue dinormalisasi menjadi `{value,label}` yang sama.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    /// Nilai `<option value>`.
    pub value: String,
    /// Teks tampilan opsi.
    pub label: String,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

impl From<&str> for SelectOption {
    fn from(value: &str) -> Self {
        Self {
            value: value.to_string(),
            label: value.to_string(),
        }
    }
}

impl From<String> for SelectOption {
    fn from(value: String) -> Self {
        Self {
            label: value.clone(),
            value,
        }
    }
}

/// Port Select.vue: dropdown lokal dengan label, placeholder, error/hint terhubung aria.
///
/// Nilai dibaca dari `value` dan dilaporkan lewat `on_change` (saat commit) dan
/// `on_input` (saat input). Caller yang menulis signal (pola v-model L1).
#[component]
pub fn Select(
    /// Nilai terpilih (setara `modelValue`/`value` Vue, `v-model`).
    #[prop(into)]
    value: Signal<String>,
    /// Pilihan yang dirender.
    #[prop(default = Vec::new(), into)]
    options: Vec<SelectOption>,
    /// Label di atas field.
    #[prop(optional, into)]
    label: Option<String>,
    /// Teks opsi placeholder (disabled, nilai `""`).
    #[prop(default = "Select an option".to_string(), into)]
    placeholder: String,
    /// Pesan error (`role="alert"`, terhubung via `aria-describedby`/`aria-errormessage`).
    #[prop(optional, into)]
    error: Option<String>,
    /// Teks bantuan (disembunyikan saat error, seperti Vue).
    #[prop(optional, into)]
    hint: Option<String>,
    /// Nonaktifkan field.
    #[prop(default = false)]
    disabled: bool,
    /// Tandai wajib diisi (`*` merah + `aria-required`).
    #[prop(default = false)]
    required: bool,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Kelas Tailwind tambahan untuk elemen `<select>`.
    #[prop(optional, into)]
    select_class: Option<String>,
    /// ID elemen select. Default: dibuat unik per instance (pengganti `useId()` Vue).
    #[prop(optional, into)]
    id: Option<String>,
    /// Dipanggil saat nilai berubah (setara emit `update:modelValue` + `change`).
    #[prop(optional, into)]
    on_change: Option<Callback<String>>,
    /// Dipanggil saat input berubah (setara emit `input` Vue, berisi nilai string).
    #[prop(optional, into)]
    on_input: Option<Callback<String>>,
) -> impl IntoView {
    let select_id = id.unwrap_or_else(next_select_id);
    let error_id = format!("{select_id}-error");
    let hint_id = format!("{select_id}-hint");
    let described_by = match (&error, &hint) {
        (Some(_), _) => Some(error_id.clone()),
        (None, Some(_)) => Some(hint_id.clone()),
        (None, None) => None,
    };
    let show_hint = error.is_none() && hint.is_some();

    let on_change_click = on_change;
    let on_input_click = on_input;
    let on_input_change = on_input;

    let wrapper_class = format!(
        "flex flex-col gap-1.5{}",
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default()
    );
    let select_class_base = format!(
        "w-full py-2.5 px-3.5 pr-10 text-sm text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm{}",
        select_class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default(),
    );
    let error_class = if error.is_some() {
        " ring-1 ring-red-500 focus:ring-2 focus:ring-red-500/40 border-red-500/40"
    } else {
        ""
    };

    let options_view = options
        .into_iter()
        .map(|option| {
            view! { <option value=option.value.clone()>{option.label.clone()}</option> }
        })
        .collect_view();

    view! {
        <div class=wrapper_class>
            {label.map(|l| {
                view! {
                    <label for=select_id.clone() class="text-sm font-medium text-text-main">
                        {l}
                        {required.then(|| view! { <span class="text-red-500 ml-1">"*"</span> })}
                    </label>
                }
            })}
            <div class="relative">
                <select
                    id=select_id.clone()
                    prop:value=move || value.get()
                    disabled=disabled
                    required=required
                    aria-required=required
                    aria-invalid=error.is_some()
                    aria-describedby=described_by.clone()
                    aria-errormessage=(error.is_some()).then_some(error_id.clone())
                    class=format!("{select_class_base}{error_class}")
                    on:change=move |ev| {
                        let next = event_target_value(&ev);
                        if let Some(cb) = on_change_click {
                            cb.run(next.clone());
                        }
                        if let Some(cb) = on_input_change {
                            cb.run(next);
                        }
                    }
                    on:input=move |ev| {
                        if let Some(cb) = on_input_click {
                            cb.run(event_target_value(&ev));
                        }
                    }
                >
                    <option value="" disabled>{placeholder}</option>
                    {options_view}
                </select>
            </div>
            {error.map(|e| {
                view! {
                    <p id=error_id.clone() role="alert" class="text-xs text-red-500 flex items-center gap-1">
                        <span aria-hidden="true" class="material-symbols-outlined text-[14px]">"error"</span>
                        {e}
                    </p>
                }
            })}
            {show_hint.then(|| {
                view! { <p id=hint_id.clone() class="text-xs text-text-muted">{hint.clone().unwrap_or_default()}</p> }
            })}
        </div>
    }
}
