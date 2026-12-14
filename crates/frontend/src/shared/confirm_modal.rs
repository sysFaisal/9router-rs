// ponytail: port dari src/shared/components/ConfirmModal.vue (Modal + Button slot footer). Footer dibangun sebagai view langsung (tanpa slot ViewFn Modal L1) agar prop `footer: Option<ViewFn>` Modal tidak perlu diisi dengan optional closure yang tidak satisfy trait Leptos; struktur panel/kelas sama persis dengan Modal.vue (size sm). Variant string Vue dipetakan ke `variant` string ("danger" default, diteruskan ke class Button Danger setara) — ganti ke `ButtonVariant` L1 bila koordinator menyelaraskan import. Penutupan dilaporkan lewat `on_close`; konfirmasi lewat `on_confirm` (caller menutup sendiri bila perlu, seperti emit Vue).
use leptos::prelude::*;

/// Port ConfirmModal.vue: dialog konfirmasi kecil berisi pesan + footer Cancel/Confirm.
///
/// Keadaan terbuka dibaca dari `open`. Klik Cancel menutup lewat `on_close`;
/// klik Confirm memanggil `on_confirm` saja (caller menutup modal sendiri).
#[component]
pub fn ConfirmModal(
    /// Apakah dialog terbuka.
    #[prop(into)]
    open: Signal<bool>,
    /// Judul header.
    #[prop(default = "Confirm".to_string(), into)]
    title: String,
    /// Pesan di badan dialog.
    #[prop(optional, into)]
    message: Option<String>,
    /// Teks tombol konfirmasi.
    #[prop(default = "Confirm".to_string(), into)]
    confirm_text: String,
    /// Teks tombol batal.
    #[prop(default = "Cancel".to_string(), into)]
    cancel_text: String,
    /// Nama variant tombol konfirmasi (`danger` default seperti Vue; selain itu `primary`).
    #[prop(default = "danger".to_string(), into)]
    variant: String,
    /// Tampilkan loading pada tombol konfirmasi (dan nonaktifkan Cancel).
    #[prop(default = false)]
    loading: bool,
    /// Dipanggil saat dialog diminta tutup (tombol close / overlay / Cancel).
    #[prop(optional, into)]
    on_close: Option<Callback<()>>,
    /// Dipanggil saat tombol konfirmasi diklik.
    #[prop(optional, into)]
    on_confirm: Option<Callback<()>>,
) -> impl IntoView {
    let message_text = message.unwrap_or_default();
    let close = on_close;
    let close_overlay = on_close;
    let cancel_click = on_close;
    let confirm_click = on_confirm;
    let confirm_class = if variant == "danger" {
        "bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted"
    } else {
        "bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted"
    };

    view! {
        {move || {
            open.get().then(|| {
                let close = close;
                let close_overlay = close_overlay;
                let cancel_click = cancel_click;
                let confirm_click = confirm_click;
                view! {
                    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
                        <div
                            class="absolute inset-0 lg-scrim fade-in"
                            on:click=move |_| {
                                if let Some(cb) = close_overlay {
                                    cb.run(());
                                }
                            }
                        />
                        <div
                            role="dialog"
                            aria-modal="true"
                            aria-label=title.clone()
                            tabindex="-1"
                            class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-sm"
                        >
                            <div class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
                                <h2 class="min-w-0 truncate text-lg font-semibold text-text-main">{title.clone()}</h2>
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
                            <div class="p-6 max-h-[calc(85vh-100px)] overflow-y-auto custom-scrollbar">
                                <p class="text-text-muted">{message_text.clone()}</p>
                            </div>
                            <div class="flex items-center justify-end gap-3 p-5 px-6 border-t border-border">
                                <button
                                    type="button"
                                    disabled=loading
                                    class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main h-9 px-4 text-sm rounded-full"
                                    on:click=move |_| {
                                        if let Some(cb) = cancel_click {
                                            cb.run(());
                                        }
                                    }
                                >
                                    {cancel_text.clone()}
                                </button>
                                <button
                                    type="button"
                                    disabled=loading
                                    class=format!(
                                        "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 {confirm_class} h-9 px-4 text-sm rounded-full"
                                    )
                                    on:click=move |_| {
                                        if let Some(cb) = confirm_click {
                                            cb.run(());
                                        }
                                    }
                                >
                                    {if loading {
                                        view! {
                                            <span aria-hidden="true" class="material-symbols-outlined animate-spin text-[18px]">
                                                "progress_activity"
                                            </span>
                                        }
                                        .into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                    {confirm_text.clone()}
                                </button>
                            </div>
                        </div>
                    </div>
                }
            })
        }}
    }
}
