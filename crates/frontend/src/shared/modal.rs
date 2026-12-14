// ponytail: port 1:1 dari src/shared/components/Modal.vue. Perilaku dialog penuh Vue (`useDialogBehavior`) tidak diporting di mode statis — hanya overlay klik-untuk-tutup + tombol close + slot footer. Komentar `ponytail:` di doc Modal menamai jalur upgrade-nya.
use leptos::prelude::*;

/// Ukuran panel Modal, setara peta `sizes` di Modal.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModalSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    Full,
}

impl ModalSize {
    fn class(self) -> &'static str {
        match self {
            Self::Sm => "max-w-sm",
            Self::Md => "max-w-md",
            Self::Lg => "max-w-lg",
            Self::Xl => "max-w-xl",
            Self::Full => "max-w-4xl",
        }
    }
}

/// Port Modal.vue: dialog di atas scrim dengan header (judul + tombol tutup),
/// konten scroll, dan footer opsional.
///
/// Keadaan terbuka dibaca dari `open`; penutupan dilaporkan lewat `on_close`
/// (caller menulis `false` ke signal-nya). Klik overlay menutup bila
/// `close_on_overlay` true. Slot `footer` ditulis sebagai closure view.
// ponytail: Escape/backdrop-focus-trap dari `useDialogBehavior` Vue tidak diporting — tambah `on:keydown` window listener bila perilaku dialog penuh dibutuhkan.
#[component]
pub fn Modal(
    /// Apakah dialog terbuka.
    #[prop(into)]
    open: Signal<bool>,
    /// Judul header.
    #[prop(optional, into)]
    title: Option<String>,
    /// Ukuran panel.
    #[prop(default = ModalSize::Md)]
    size: ModalSize,
    /// Izinkan klik overlay untuk menutup.
    #[prop(default = true)]
    close_on_overlay: bool,
    /// Tampilkan baris header (judul + tombol close). Di Vue default true.
    #[prop(default = true)]
    show_traffic_lights: bool,
    /// Kelas Tailwind tambahan untuk panel.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil saat dialog diminta tutup (tombol close / overlay).
    #[prop(optional, into)]
    on_close: Option<Callback<()>>,
    /// Slot footer di bawah konten. Default: tidak ada footer.
    #[prop(optional, into)]
    footer: Option<ViewFn>,
    /// Isi dialog. `ChildrenFn` (bukan `Children`) karena dialog dapat dibuka/tutup berulang.
    children: ChildrenFn,
) -> impl IntoView {
    let panel_class = format!(
        "relative w-full lg-glass-strong rounded-[28px] lg-materialize {}{}",
        size.class(),
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default(),
    );
    let has_footer = footer.is_some();
    let close = on_close;
    let close_overlay = on_close;

    view! {
        {move || {
            open.get().then(|| {
                let close = close;
                let close_overlay = close_overlay;
                view! {
                    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                        <div
                            class="absolute inset-0 lg-scrim fade-in"
                            on:click=move |_| {
                                if close_on_overlay {
                                    if let Some(cb) = close_overlay {
                                        cb.run(());
                                    }
                                }
                            }
                        />
                        <div
                            role="dialog"
                            aria-modal="true"
                            aria-label=title.clone().unwrap_or_else(|| "Dialog".to_string())
                            tabindex="-1"
                            class=panel_class.clone()
                        >
                            {(title.is_some() || show_traffic_lights).then(|| {
                                view! {
                                    <div class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
                                        {title.clone().map(|t| {
                                            view! {
                                                <h2 class="min-w-0 truncate text-lg font-semibold text-text-main">{t}</h2>
                                            }
                                        })}
                                        <button
                                            type="button"
                                            aria-label="Close"
                                            class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/[0.04] hover:text-text-main dark:hover:bg-white/8"
                                            on:click=move |_| {
                                                if let Some(cb) = close {
                                                    cb.run(());
                                                }
                                            }
                                        >
                                            <span class="material-symbols-outlined text-[18px]">"close"</span>
                                        </button>
                                    </div>
                                }
                            })}
                            <div class="p-6 max-h-[calc(85vh-100px)] overflow-y-auto custom-scrollbar">
                                {children()}
                            </div>
                            {has_footer.then(|| {
                                view! {
                                    <div class="flex items-center justify-end gap-3 p-5 px-6 border-t border-border">
                                        {footer.clone().map(|f| f.run())}
                                    </div>
                                }
                            })}
                        </div>
                    </div>
                }
            })
        }}
    }
}
