// ponytail: port 1:1 dari src/shared/components/Avatar.vue. `src` memakai backgroundImage style (sama seperti Vue), bukan <img>; fallback inisial + warna dari nama sama.
use leptos::prelude::*;

/// Ukuran Avatar, setara peta `sizes` di Avatar.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl AvatarSize {
    fn class(self) -> &'static str {
        match self {
            Self::Xs => "size-6 text-xs",
            Self::Sm => "size-8 text-sm",
            Self::Md => "size-10 text-base",
            Self::Lg => "size-12 text-lg",
            Self::Xl => "size-16 text-xl",
        }
    }
}

const COLORS: &[&str] = &[
    "bg-red-500",
    "bg-orange-500",
    "bg-amber-500",
    "bg-yellow-500",
    "bg-lime-500",
    "bg-green-500",
    "bg-emerald-500",
    "bg-teal-500",
    "bg-cyan-500",
    "bg-sky-500",
    "bg-blue-500",
    "bg-indigo-500",
    "bg-violet-500",
    "bg-purple-500",
    "bg-fuchsia-500",
    "bg-pink-500",
    "bg-rose-500",
];

fn get_initials(name: Option<&str>) -> String {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return "?".to_string();
    };
    let mut parts = name.split_whitespace();
    let first = parts.next().and_then(|p| p.chars().next());
    match (first, parts.next().and_then(|p| p.chars().next())) {
        (Some(a), Some(b)) => format!("{}{}", a, b).to_uppercase(),
        (Some(a), None) => {
            let mut initials = name.chars().take(2).collect::<String>().to_uppercase();
            if initials.chars().count() == 1 {
                initials.push(a);
            }
            initials
        }
        (None, _) => "?".to_string(),
    }
}

fn get_color_from_name(name: Option<&str>) -> &'static str {
    match name.and_then(|n| n.chars().next()) {
        None => "bg-brand-600",
        Some(c) => COLORS[(c as usize) % COLORS.len()],
    }
}

/// Port Avatar.vue: lingkaran foto (`backgroundImage`) atau inisial berwarna dari nama.
#[component]
pub fn Avatar(
    /// URL gambar latar. Absen = tampilkan inisial dari `name`.
    #[prop(optional, into)]
    src: Option<String>,
    /// Label aksesibel (`aria-label`).
    #[prop(default = "Avatar".to_string(), into)]
    alt: String,
    /// Nama untuk inisial dan warna fallback.
    #[prop(optional, into)]
    name: Option<String>,
    /// Ukuran avatar.
    #[prop(default = AvatarSize::Md)]
    size: AvatarSize,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
) -> impl IntoView {
    let tail = class
        .as_deref()
        .map(|c| format!(" {c}"))
        .unwrap_or_default();

    match src {
        Some(src) if !src.is_empty() => view! {
            <div
                class=format!(
                    "rounded-full bg-cover bg-center bg-no-repeat ring-2 ring-white dark:ring-surface-dark shadow-sm {}{tail}",
                    size.class()
                )
                style=format!("background-image:url({src})")
                role="img"
                aria-label=alt
            />
        }
        .into_any(),
        _ => {
            let initials = get_initials(name.as_deref());
            let color = get_color_from_name(name.as_deref());
            view! {
                <div
                    class=format!(
                        "rounded-full flex items-center justify-center font-semibold text-white ring-2 ring-white dark:ring-surface-dark shadow-sm {} {color}{tail}",
                        size.class()
                    )
                    role="img"
                    aria-label=alt
                >
                    {initials}
                </div>
            }
            .into_any()
        }
    }
}
