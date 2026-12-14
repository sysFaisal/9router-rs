// ponytail: port 1:1 dari src/shared/components/Loading.vue. Named export Vue (Spinner/PageLoading/Skeleton/CardSkeleton) menjadi varian prop `type` seperti Vue.
use leptos::prelude::*;

/// Jenis tampilan loading, setara prop `type` di Loading.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadingType {
    /// Ikon spinner kecil (`progress_activity` berputar).
    #[default]
    Spinner,
    /// Layar penuh dengan spinner besar + pesan.
    Page,
    /// Kotak skeleton berdenyut.
    Skeleton,
    /// Kerangka kartu skeleton.
    Card,
}

/// Ukuran ikon spinner, setara peta `sizes` di Loading.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadingSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl LoadingSize {
    fn class(self) -> &'static str {
        match self {
            Self::Sm => "size-4",
            Self::Md => "size-6",
            Self::Lg => "size-8",
            Self::Xl => "size-12",
        }
    }
}

/// Port Loading.vue: spinner, page loading, skeleton, atau card skeleton.
#[component]
pub fn Loading(
    /// Jenis tampilan.
    #[prop(default = LoadingType::Spinner)]
    #[allow(clippy::wrong_self_convention)]
    r#type: LoadingType,
    /// Ukuran ikon spinner (hanya varian `Spinner`).
    #[prop(default = LoadingSize::Md)]
    size: LoadingSize,
    /// Pesan di bawah spinner (hanya varian `Page`).
    #[prop(default = "Loading...".to_string(), into)]
    message: String,
    /// Kelas Tailwind tambahan (spinner & skeleton).
    #[prop(optional, into)]
    class: Option<String>,
) -> impl IntoView {
    let tail = class
        .as_deref()
        .map(|c| format!(" {c}"))
        .unwrap_or_default();

    match r#type {
        LoadingType::Page => view! {
            <div class="fixed inset-0 z-50 flex flex-col items-center justify-center bg-bg">
                <span class="material-symbols-outlined animate-spin text-brand-600 size-12">
                    "progress_activity"
                </span>
                <p class="mt-4 text-text-muted">{message}</p>
            </div>
        }
        .into_any(),
        LoadingType::Skeleton => view! {
            <div class=format!("animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10{tail}") />
        }
        .into_any(),
        LoadingType::Card => view! {
            <div class="p-6 rounded-[18px] lg-surface">
                <div class="flex items-center justify-between mb-4">
                    <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-4 w-24" />
                    <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 size-10 rounded-[10px]" />
                </div>
                <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-8 w-16 mb-2" />
                <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-3 w-20" />
            </div>
        }
        .into_any(),
        LoadingType::Spinner => view! {
            <span class=format!(
                "material-symbols-outlined animate-spin text-brand-600 {}{tail}",
                size.class()
            )>"progress_activity"</span>
        }
        .into_any(),
    }
}
