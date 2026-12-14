// ponytail: port 1:1 dari src/shared/components/Drawer.vue. Perilaku dialog Vue (`useDialogBehavior`: Escape untuk tutup, fokus panel, trap fokus, scroll lock) tidak diporting di mode statis — hanya overlay klik-untuk-tutup + tombol close + slot konten, sama seperti Modal L1. Lihat komentar `ponytail:` di bawah.
use leptos::prelude::*;

/// Lebar panel Drawer, setara peta `widths` di Drawer.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawerWidth {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    Full,
}

impl DrawerWidth {
    fn class(self) -> &'static str {
        match self {
            Self::Sm => "w-[400px]",
            Self::Md => "w-[500px]",
            Self::Lg => "w-[600px]",
            Self::Xl => "w-[800px]",
            Self::Full => "w-full",
        }
    }
}

/// Port Drawer.vue: panel samping kanan di atas scrim dengan header (judul + tombol tutup).
///
/// Keadaan terbuka dibaca dari `open`; penutupan dilaporkan lewat `on_close`
/// (caller menulis `false` ke signal-nya).
// ponytail: Escape/backdrop-focus-trap/scroll-lock dari `useDialogBehavior` Vue tidak diporting — tambah `on:keydown` window listener bila perilaku dialog penuh dibutuhkan.
#[component]
pub fn Drawer(
    /// Apakah drawer terbuka.
    #[prop(into)]
    open: Signal<bool>,
    /// Judul header.
    #[prop(optional, into)]
    title: Option<String>,
    /// Lebar panel.
    #[prop(default = DrawerWidth::Md)]
    width: DrawerWidth,
    /// Kelas Tailwind tambahan untuk panel.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil saat drawer diminta tutup (tombol close / overlay).
    #[prop(optional, into)]
    on_close: Option<Callback<()>>,
    /// Isi drawer. `ChildrenFn` (bukan `Children`) karena drawer dapat dibuka/tutup berulang.
    children: ChildrenFn,
) -> impl IntoView {
    let panel_class = format!(
        "absolute right-0 top-0 h-full lg-glass-strong flex flex-col max-w-full slide-in-right border-l border-border rounded-l-[28px] overflow-hidden {}{}",
        width.class(),
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default(),
    );
    let close = on_close;
    let close_overlay = on_close;

    view! {
        {move || {
            open.get().then(|| {
                let close = close;
                let close_overlay = close_overlay;
                view! {
                    <div class="fixed inset-0 z-50">
                        <div
                            class="absolute inset-0 lg-scrim fade-in cursor-pointer"
                            aria-hidden="true"
                            on:click=move |_| {
                                if let Some(cb) = close_overlay {
                                    cb.run(());
                                }
                            }
                        />
                        <div
                            role="dialog"
                            aria-modal="true"
                            aria-label=title.clone().unwrap_or_else(|| "Panel".to_string())
                            tabindex="-1"
                            class=panel_class.clone()
                        >
                            <div class="flex items-center justify-between p-6 border-b border-border flex-shrink-0">
                                <div class="flex items-center gap-3">
                                    {title.clone().map(|t| {
                                        view! {
                                            <h2 class="text-lg font-semibold text-text-main">{t}</h2>
                                        }
                                    })}
                                </div>
                                <button
                                    type="button"
                                    aria-label="Close panel"
                                    class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
                                    on:click=move |_| {
                                        if let Some(cb) = close {
                                            cb.run(());
                                        }
                                    }
                                >
                                    <span class="material-symbols-outlined text-[20px]">"close"</span>
                                </button>
                            </div>
                            <div class="flex-1 overflow-y-auto p-6 custom-scrollbar">{children()}</div>
                        </div>
                    </div>
                }
            })
        }}
    }
}
