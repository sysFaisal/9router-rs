use leptos::prelude::*;

/// Port 1:1 dari `src/shared/components/layouts/AuthLayout.vue`.
///
/// `ThemeToggle` (variant `card`) adalah komponen shared di luar scope tugas
/// ini, jadi di sini dipakai stub lokal inert (lihat
/// [`PreviewThemeToggle`]); ganti dengan komponen shared sungguhan saat
/// terport.
#[component]
pub fn AuthLayout(children: Children) -> impl IntoView {
    view! {
        <div class="min-h-screen flex flex-col relative bg-bg lg-stage transition-colors duration-500 overflow-x-hidden selection:bg-primary/20 selection:text-primary">
            <div class="lg-ambient" aria-hidden="true">
                <span class="lg-blob lg-blob-1" />
                <span class="lg-blob lg-blob-2" />
                <span class="lg-blob lg-blob-3" />
            </div>
            <div class="absolute top-6 right-6 z-20">
                <PreviewThemeToggle variant="card" />
            </div>
            <main class="flex-1 flex flex-col items-center justify-center p-4 sm:p-6 z-10 w-full h-full">
                {children()}
            </main>
        </div>
    }
}

/// Stub lokal `ThemeToggle.vue` (default/card), inert.
///
/// ponytail: tema asal membaca preferensi lokal + apply class `dark` — di
/// slice statis hanya toggle signal lokal tanpa efek global; ganti dengan
/// komponen shared `ThemeToggle` saat terport.
#[component]
pub fn PreviewThemeToggle(#[prop(optional, into)] variant: Option<String>) -> impl IntoView {
    let (is_dark, set_is_dark) = signal(false);
    let is_card = variant.as_deref() == Some("card");
    let classes = if is_card {
        "flex items-center justify-center size-11 rounded-full lg-glass lg-interactive text-text-muted hover:text-brand-600 group"
    } else {
        "flex items-center justify-center size-8 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
    };
    view! {
        <button
            type="button"
            class=classes
            aria-label=move || format!("Switch to {} mode", if is_dark.get() { "light" } else { "dark" })
            title=move || format!("Switch to {} mode", if is_dark.get() { "light" } else { "dark" })
            on:click=move |_| set_is_dark.update(|dark| *dark = !*dark)
        >
            <span
                class=if is_card {
                    "material-symbols-outlined transition-transform duration-300 group-hover:rotate-12"
                } else {
                    "material-symbols-outlined"
                }
                style="font-size: 18px"
            >
                {move || if is_dark.get() { "light_mode" } else { "dark_mode" }}
            </span>
        </button>
    }
}
