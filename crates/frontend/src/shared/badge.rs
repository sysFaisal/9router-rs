// ponytail: port 1:1 dari src/shared/components/Badge.vue.
use leptos::prelude::*;

/// Variant warna Badge, setara peta `variants` di Badge.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeVariant {
    #[default]
    Default,
    Neutral,
    Primary,
    Success,
    Warning,
    Error,
    Info,
}

impl BadgeVariant {
    fn class(self) -> &'static str {
        match self {
            Self::Default | Self::Neutral => "bg-surface-2 text-text-muted",
            Self::Primary => "bg-brand-500/10 text-brand-700 dark:text-brand-300",
            Self::Success => "bg-green-500/10 text-green-700 dark:text-green-400",
            Self::Warning => "bg-amber-500/10 text-amber-700 dark:text-amber-400",
            Self::Error => "bg-red-500/10 text-red-700 dark:text-red-400",
            Self::Info => "bg-blue-500/10 text-blue-700 dark:text-blue-400",
        }
    }

    fn dot_class(self) -> &'static str {
        match self {
            Self::Success => "bg-green-500",
            Self::Warning => "bg-yellow-500",
            Self::Error => "bg-red-500",
            Self::Info => "bg-blue-500",
            Self::Primary => "bg-brand-500",
            Self::Default | Self::Neutral => "bg-gray-500",
        }
    }
}

/// Ukuran Badge, setara peta `sizes` di Badge.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl BadgeSize {
    fn class(self) -> &'static str {
        match self {
            Self::Sm => "px-2 py-0.5 text-[10px]",
            Self::Md => "px-2.5 py-1 text-xs",
            Self::Lg => "px-3 py-1.5 text-sm",
        }
    }
}

/// Port Badge.vue: label kecil pill dengan variant warna, ukuran, dot status, dan ikon opsional.
#[component]
pub fn Badge(
    /// Variant warna.
    #[prop(default = BadgeVariant::Default)]
    variant: BadgeVariant,
    /// Ukuran.
    #[prop(default = BadgeSize::Md)]
    size: BadgeSize,
    /// Tampilkan dot status berwarna di kiri.
    #[prop(default = false)]
    dot: bool,
    /// Nama ikon Material Symbols (14px) di kiri label.
    #[prop(optional, into)]
    icon: Option<String>,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
    /// Isi badge.
    children: Children,
) -> impl IntoView {
    let class = format!(
        "inline-flex items-center gap-1.5 rounded-full font-semibold border border-black/[0.06] dark:border-white/10 {} {}{}",
        variant.class(),
        size.class(),
        class.as_deref().map(|c| format!(" {c}")).unwrap_or_default(),
    );

    view! {
        <span class=class>
            {dot.then(|| view! { <span class=format!("size-1.5 rounded-full {}", variant.dot_class()) /> })}
            {icon.map(|name| {
                view! { <span class="material-symbols-outlined text-[14px]">{name}</span> }
            })}
            {children()}
        </span>
    }
}
