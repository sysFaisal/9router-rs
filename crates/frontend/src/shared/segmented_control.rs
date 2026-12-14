// ponytail: port 1:1 dari src/shared/components/SegmentedControl.vue. v-model Vue (`modelValue`/`value`) = `value: Signal<String>` + `on_change: Callback<String>` (kontrol lokal murni); prop `onChange` fungsi Vue dipetakan ke `on_change`. Nilai opsi dibandingkan sebagai String (Vue menerima String|Number|Boolean; caller mengonversi).
use leptos::prelude::*;

/// Ukuran SegmentedControl, setara peta `sizes` di SegmentedControl.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SegmentedSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl SegmentedSize {
    fn class(self) -> &'static str {
        match self {
            Self::Sm => "h-7 text-xs",
            Self::Md => "h-9 text-sm",
            Self::Lg => "h-11 text-base",
        }
    }
}

/// Opsi SegmentedControl, setara objek `{value,label,icon?}` di SegmentedControl.vue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentedOption {
    /// Nilai opsi (dibandingkan dengan `value` Signal).
    pub value: String,
    /// Teks tampilan opsi.
    pub label: String,
    /// Nama ikon Material Symbols opsional di kiri label.
    pub icon: Option<String>,
}

impl SegmentedOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
        }
    }

    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

impl From<&str> for SegmentedOption {
    fn from(value: &str) -> Self {
        Self::new(value, value)
    }
}

impl From<String> for SegmentedOption {
    fn from(value: String) -> Self {
        Self::new(value.clone(), value)
    }
}

/// Port SegmentedControl.vue: grup tombol pilihan tunggal dengan penanda aktif.
///
/// Keadaan aktif dibaca dari `value`; pilihan dilaporkan lewat `on_change`.
/// Caller yang menulis signal (pola v-model L1).
#[component]
pub fn SegmentedControl(
    /// Nilai opsi aktif (setara `modelValue`/`value` Vue).
    #[prop(into)]
    value: Signal<String>,
    /// Pilihan yang dirender.
    #[prop(default = Vec::new(), into)]
    options: Vec<SegmentedOption>,
    /// Ukuran tombol.
    #[prop(default = SegmentedSize::Md)]
    size: SegmentedSize,
    /// Label aksesibel grup (`aria-label`).
    #[prop(default = "View".to_string(), into)]
    aria_label: String,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil dengan nilai opsi terpilih (setara emit `update:modelValue` + `change`).
    #[prop(optional, into)]
    on_change: Option<Callback<String>>,
) -> impl IntoView {
    let on_click = on_change;
    let options_view = options
        .into_iter()
        .map(|option| {
            let active_value = option.value.clone();
            let class_value = option.value.clone();
            let click_value = option.value.clone();
            view! {
                <button
                    type="button"
                    aria-pressed=move || value.get() == active_value
                    class=move || {
                        format!(
                            "lg-btn shrink-0 px-4 rounded-full font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)] {} {}",
                            size.class(),
                            if value.get() == class_value {
                                "lg-segment-active bg-white/90 text-text-main dark:bg-white/12"
                            } else {
                                "text-text-muted hover:text-text-main"
                            },
                        )
                    }
                    on:click=move |_| {
                        if let Some(cb) = on_click {
                            cb.run(click_value.clone());
                        }
                    }
                >
                    {option.icon.clone().map(|name| {
                        view! {
                            <span class="material-symbols-outlined text-[16px] mr-1.5">{name}</span>
                        }
                    })}
                    {option.label.clone()}
                </button>
            }
        })
        .collect_view();

    view! {
        <div
            role="group"
            aria-label=aria_label
            class=format!(
                "inline-flex items-center p-1 rounded-full overflow-x-auto lg-inset{}",
                class
                    .as_deref()
                    .map(|c| format!(" {c}"))
                    .unwrap_or_default(),
            )
        >
            {options_view}
        </div>
    }
}
