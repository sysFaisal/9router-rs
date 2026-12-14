// ponytail: port 1:1 dari src/shared/components/Toggle.vue. v-model Vue = `checked: Signal<bool>` + `on_change: Callback<bool>`; komponen tidak mengubah signal sendiri (terkontrol penuh, seperti Vue tanpa modelValue).
use leptos::prelude::*;

/// Ukuran Toggle, setara peta `sizes` di Toggle.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToggleSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl ToggleSize {
    fn track(self) -> &'static str {
        match self {
            Self::Sm => "w-8 h-4",
            Self::Md => "w-11 h-6",
            Self::Lg => "w-14 h-7",
        }
    }

    fn thumb(self) -> &'static str {
        match self {
            Self::Sm => "size-3",
            Self::Md => "size-5",
            Self::Lg => "size-6",
        }
    }

    fn translate(self) -> &'static str {
        match self {
            Self::Sm => "translate-x-4",
            Self::Md => "translate-x-5",
            Self::Lg => "translate-x-7",
        }
    }
}

/// Port Toggle.vue: sakelar (switch) dengan label/deskripsi di sampingnya.
///
/// Terkontrol penuh: keadaan dibaca dari `checked` dan perubahan dilaporkan
/// lewat `on_change` dengan nilai berikutnya (`!checked`). Caller yang menulis signal.
#[component]
pub fn Toggle(
    /// Keadaan saat ini (setara `modelValue`/`checked` Vue).
    #[prop(into)]
    checked: Signal<bool>,
    /// Label aksesibel (`aria-label`) saat label/deskripsi visual tidak ada; juga `title` atribut.
    #[prop(optional, into)]
    label: Option<String>,
    /// Teks label visual di kanan sakelar.
    #[prop(optional, into)]
    display_label: Option<String>,
    /// Teks deskripsi kecil di bawah label visual.
    #[prop(optional, into)]
    description: Option<String>,
    /// Atribut `title` HTML pada tombol sakelar.
    #[prop(optional, into)]
    title: Option<String>,
    /// Nonaktifkan sakelar.
    #[prop(default = false)]
    disabled: bool,
    /// Ukuran sakelar.
    #[prop(default = ToggleSize::Md)]
    size: ToggleSize,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil dengan nilai berikutnya saat diklik (setara emit `update:modelValue` + `change`).
    #[prop(optional, into)]
    on_change: Option<Callback<bool>>,
) -> impl IntoView {
    let aria_label = label
        .clone()
        .or_else(|| title.clone())
        .or_else(|| description.clone())
        .unwrap_or_else(|| "Toggle".to_string());
    let wrapper_class = format!(
        "flex items-center gap-3{}",
        [
            disabled.then_some("opacity-50 cursor-not-allowed"),
            class.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(|c| format!(" {c}"))
        .collect::<String>(),
    );
    let on_click = on_change;

    view! {
        <div class=wrapper_class>
            <button
                type="button"
                role="switch"
                aria-checked=move || checked.get()
                aria-label=aria_label
                title=title
                disabled=disabled
                class=move || {
                    format!(
                        "relative inline-flex shrink-0 cursor-pointer rounded-full before:absolute before:-inset-2.5 transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)] focus:outline-none focus:ring-2 focus:ring-brand-500/30 {} {}{}",
                        if checked.get() { "bg-brand-600" } else { "lg-inset" },
                        size.track(),
                        if disabled { " cursor-not-allowed" } else { "" },
                    )
                }
                on:click=move |_| {
                    if disabled {
                        return;
                    }
                    if let Some(cb) = on_click {
                        cb.run(!checked.get_untracked());
                    }
                }
            >
                <span
                    class=move || {
                        format!(
                            "pointer-events-none inline-block rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.20)] transform transition duration-300 [transition-timing-function:var(--lg-ease-spring)] {} {} mt-0.5",
                            if checked.get() {
                                size.translate()
                            } else {
                                "translate-x-0.5"
                            },
                            size.thumb(),
                        )
                    }
                />
            </button>
            {move || {
                (display_label.is_some() || description.is_some()).then(|| {
                    view! {
                        <div class="flex flex-col">
                            {display_label.clone().map(|l| {
                                view! { <span class="text-sm font-medium text-text-main">{l}</span> }
                            })}
                            {description.clone().map(|d| {
                                view! { <span class="text-xs text-text-muted">{d}</span> }
                            })}
                        </div>
                    }
                })
            }}
        </div>
    }
}
