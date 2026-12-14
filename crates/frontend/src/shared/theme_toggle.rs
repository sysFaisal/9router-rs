// ponytail: port ThemeToggle.vue (`useTheme` + Pinia store) ke mode statis. Store Vue menyediakan tema persisten (system/light/dark) + apply class `dark` di root + listener matchMedia; di sini store tidak terport (di luar scope L2) — komponen membaca/menulis class `dark` pada `<html>` secara lokal dan hanya men-trigger lewat callback `on_toggle` bila caller menyediakan (absen = klik no-op). Klik default hanya mengganti class `dark` di root (visual 1:1), tanpa persistensi/penyimpanan kredensial; sinkronkan dengan store global saat terport.
use leptos::prelude::*;

/// Variant visual ThemeToggle, setara peta `variants` di ThemeToggle.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeToggleVariant {
    #[default]
    Default,
    Card,
}

/// Port ThemeToggle.vue: tombol ikon mode gelap/terang.
///
/// Ikon dan label selalu diperbarui mengikuti class `dark` di `<html>`
/// (dibaca saat render). Klik mengganti class itu; bila caller memasang
/// `on_toggle`, callback dipanggil lebih dulu dan toggle DOM dilewati —
/// caller mengurus apply tema sendiri (mis. menulis signal global).
#[component]
pub fn ThemeToggle(
    /// Variant visual tombol.
    #[prop(default = ThemeToggleVariant::Default)]
    variant: ThemeToggleVariant,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil saat tombol diklik. Absen = toggle class `dark` lokal saja; ada = caller yang mengurus tema.
    #[prop(optional, into)]
    on_toggle: Option<Callback<()>>,
    /// Keadaan gelap saat ini. Absen = dibaca dari class `dark` di `<html>`; berikan signal global bila store terport.
    #[prop(optional, into)]
    is_dark: Option<Signal<bool>>,
) -> impl IntoView {
    let button_class = match variant {
        ThemeToggleVariant::Card => {
            "flex items-center justify-center size-11 rounded-full lg-glass lg-interactive text-text-muted hover:text-brand-600 group"
        }
        ThemeToggleVariant::Default => {
            "flex items-center justify-center size-8 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
        }
    };
    let button_class = format!(
        "{button_class}{}",
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default(),
    );
    let icon_class = match variant {
        ThemeToggleVariant::Card => {
            "material-symbols-outlined transition-transform duration-300 group-hover:rotate-12"
        }
        ThemeToggleVariant::Default => "material-symbols-outlined",
    };

    let dark = move || match is_dark {
        Some(signal) => signal.get(),
        None => root_is_dark(),
    };

    let on_click_toggle = on_toggle;
    view! {
        <button
            type="button"
            class=button_class.clone()
            aria-label=move || format!("Switch to {} mode", if dark() { "light" } else { "dark" })
            title=move || format!("Switch to {} mode", if dark() { "light" } else { "dark" })
            on:click=move |_| {
                if let Some(cb) = on_click_toggle {
                    cb.run(());
                } else {
                    toggle_root_dark();
                }
            }
        >
            <span class=icon_class style="font-size: 18px">
                {move || if dark() { "light_mode" } else { "dark_mode" }}
            </span>
        </button>
    }
}

fn root_is_dark() -> bool {
    document()
        .document_element()
        .map(|el| el.class_list().contains("dark").unwrap_or(false))
        .unwrap_or(false)
}

fn toggle_root_dark() {
    if let Some(root) = document().document_element() {
        let _ = root.class_list().toggle("dark");
    }
}
