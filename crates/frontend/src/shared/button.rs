// ponytail: port 1:1 dari src/shared/components/Button.vue. `v-bind="$attrs"` tidak dipetakan (atribut diteruskan): caller pakai prop `class` + `onclick`.
use leptos::prelude::*;

/// Variant visual tombol, setara peta `variants` di Button.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Outline,
    Ghost,
    Danger,
    Success,
}

impl ButtonVariant {
    fn class(self) -> &'static str {
        match self {
            Self::Primary => {
                "bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted"
            }
            Self::Secondary => {
                "bg-white/50 hover:bg-white/65 dark:bg-white/10 dark:hover:bg-white/14 border border-border text-text-main disabled:opacity-50"
            }
            Self::Outline => {
                "bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05]"
            }
            Self::Ghost => {
                "text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main"
            }
            Self::Danger => {
                "bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted"
            }
            Self::Success => {
                "bg-green-700 hover:bg-green-800 text-white disabled:bg-surface-3 disabled:text-text-muted"
            }
        }
    }
}

/// Ukuran tombol, setara peta `sizes` di Button.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl ButtonSize {
    fn class(self) -> &'static str {
        match self {
            Self::Xs => "h-6 px-2.5 text-[11px] rounded-full gap-1.5",
            Self::Sm => "h-7 px-3 text-xs rounded-full",
            Self::Md => "h-9 px-4 text-sm rounded-full",
            Self::Lg => "h-11 px-6 text-sm rounded-full",
        }
    }

    fn icon_class(self) -> &'static str {
        if self == Self::Xs {
            "text-[14px]"
        } else {
            "text-[18px]"
        }
    }
}

/// Port Button.vue: tombol dengan variant/size, ikon kiri/kanan (Material Symbols),
/// state loading (spinner + disabled), dan callback `onclick`.
#[component]
pub fn Button(
    /// Variant visual tombol.
    #[prop(default = ButtonVariant::Primary)]
    variant: ButtonVariant,
    /// Ukuran tombol.
    #[prop(default = ButtonSize::Md)]
    size: ButtonSize,
    /// Atribut `type` HTML (`button`/`submit`/`reset`).
    #[prop(default = "button".to_string(), into)]
    #[allow(clippy::wrong_self_convention)]
    r#type: String,
    /// Nama ikon Material Symbols di kiri label.
    #[prop(optional, into)]
    icon: Option<String>,
    /// Nama ikon Material Symbols di kanan label (disembunyikan saat loading).
    #[prop(optional, into)]
    icon_right: Option<String>,
    /// Nonaktifkan tombol.
    #[prop(default = false)]
    disabled: bool,
    /// Tampilkan spinner dan nonaktifkan tombol selama loading.
    #[prop(default = false)]
    loading: bool,
    /// Lebar penuh (`w-full`).
    #[prop(default = false)]
    full_width: bool,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
    /// Callback klik. Absen = no-op.
    #[prop(optional, into)]
    onclick: Option<Callback<()>>,
    /// Isi tombol.
    children: Children,
) -> impl IntoView {
    let is_disabled = move || disabled || loading;
    let class = format!(
        "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 {} {}{}{}",
        variant.class(),
        size.class(),
        if full_width { " w-full" } else { "" },
        class.as_deref().map(|c| format!(" {c}")).unwrap_or_default(),
    );
    let icon_class = size.icon_class().to_string();
    let icon = icon.clone();
    let icon_right = icon_right.clone();

    view! {
        <button
            type=r#type
            class=class
            disabled=is_disabled
            on:click=move |_| {
                if let Some(cb) = onclick {
                    cb.run(());
                }
            }
        >
            {if loading {
                view! {
                    <span aria-hidden="true" class=format!("material-symbols-outlined animate-spin {icon_class}")>"progress_activity"</span>
                }
                .into_any()
            } else if let Some(name) = icon.clone() {
                view! {
                    <span aria-hidden="true" class=format!("material-symbols-outlined {icon_class}")>{name}</span>
                }
                .into_any()
            } else {
                ().into_any()
            }}
            {children()}
            {if !loading {
                match icon_right.clone() {
                    Some(name) => view! {
                        <span aria-hidden="true" class=format!("material-symbols-outlined {icon_class}")>{name}</span>
                    }
                    .into_any(),
                    None => ().into_any(),
                }
            } else {
                ().into_any()
            }}
        </button>
    }
}
