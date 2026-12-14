use leptos::prelude::*;
use leptos::tachys::dom::document;
use leptos_router::hooks::use_location;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

// ponytail: web_sys bukan dependensi langsung crate ini — dipakai lewat re-export leptos (#[doc(hidden)] pub use web_sys). Tambah dependensi web_sys langsung bila re-export ini berubah.
use leptos::web_sys;

use crate::layout::header::Header;
use crate::layout::sidebar::Sidebar;

#[allow(dead_code)]
#[derive(Clone, Copy)]
struct Toast {
    id: u64,
    kind: ToastKind,
    title: Option<&'static str>,
    message: &'static str,
    dismissible: bool,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
enum ToastKind {
    Success,
    Error,
    Warning,
    Info,
}

impl ToastKind {
    fn wrapper_class(self) -> &'static str {
        match self {
            ToastKind::Success => {
                "border-green-500/30 bg-green-500/10 text-green-700 dark:text-green-400"
            }
            ToastKind::Error => "border-red-500/30 bg-red-500/10 text-red-600 dark:text-red-400",
            ToastKind::Warning => {
                "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-400"
            }
            ToastKind::Info => "border-blue-500/30 bg-blue-500/10 text-blue-600 dark:text-blue-400",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            ToastKind::Success => "check_circle",
            ToastKind::Error => "error",
            ToastKind::Warning => "warning",
            ToastKind::Info => "info",
        }
    }
}

// ponytail: notificationStore asal Pinia — di slice statis daftar kosong; toast lokal tidak pernah muncul kecuali store sungguhan diport.
const PREVIEW_NOTIFICATIONS: &[Toast] = &[];

/// Port 1:1 dari `src/shared/components/layouts/DashboardLayout.vue`
/// (+ `src/app/(dashboard)/layout.vue` yang hanya membungkusnya dengan
/// `<RouterView/>` sebagai children).
///
/// Props untuk koordinator:
/// - `children: Children` — view halaman aktif. Pakai `<Outlet/>` untuk
///   nested routing, atau view halaman langsung untuk flat routing.
/// - `notifications: Option<Vec<...>>` belum diekspos sebagai prop; daftar
///   saat ini konstanta kosong `PREVIEW_NOTIFICATIONS` (lihat catatan di
///   `worker_done`). Tambah prop `initial_notifications` bila store
///   notifikasi sudah ada.
/// - Pathname dibaca dari `use_location()`; harus di dalam `<Router>`.
#[component]
pub fn DashboardLayout(children: Children) -> impl IntoView {
    let location = use_location();
    let pathname = location.pathname;

    let (sidebar_open, set_sidebar_open) = signal(false);
    let (notifications, set_notifications) = signal(PREVIEW_NOTIFICATIONS.to_vec());

    // Escape menutup sidebar mobile (padanan onMounted asal).
    {
        let set_sidebar_open = set_sidebar_open;
        let closure = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            if event.key() == "Escape" {
                set_sidebar_open.set(false);
            }
        }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
        {
            let doc = document();
            let _ =
                doc.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
        }
        // ponytail: Closure wasm-bindgen tidak Send sehingga tidak bisa dipindah ke on_cleanup — listener sengaja di-forget (layout seumur halaman). Tambah removal closure saat dibungkus SendWrapper.
        closure.forget();
    }

    // Class `lg-sidebar-open` di <html> mengikuti state sidebar (padanan watch asal).
    Effect::new(move |_| {
        if let Some(class_list) = document().document_element().map(|el| el.class_list()) {
            if sidebar_open.get() {
                let _ = class_list.add_1("lg-sidebar-open");
            } else {
                let _ = class_list.remove_1("lg-sidebar-open");
            }
        }
    });

    let is_basic_chat = Memo::new(move |_| pathname.get() == "/dashboard/basic-chat");

    view! {
        <div class="flex h-dvh w-full overflow-hidden bg-bg lg-stage lg-app-shell">
            <div class="lg-ambient" aria-hidden="true">
                <span class="lg-blob lg-blob-1" />
                <span class="lg-blob lg-blob-2" />
                <span class="lg-blob lg-blob-3" />
            </div>

            <div class="lg-toast-region fixed z-[80] flex w-[min(92vw,380px)] flex-col gap-2">
                {move || {
                    notifications
                        .get()
                        .into_iter()
                        .map(|toast| {
                            let id = toast.id;
                            view! {
                                <div class=format!(
                                    "lg-toast lg-materialize rounded-[18px] border px-3.5 py-2.5 {}",
                                    toast.kind.wrapper_class(),
                                )>
                                    <div class="flex items-start gap-2">
                                        <span class="material-symbols-outlined text-[18px] leading-5">{toast.kind.icon()}</span>
                                        <div class="min-w-0 flex-1">
                                            {toast.title.map(|title| {
                                                view! { <p class="text-xs font-semibold mb-0.5">{title}</p> }
                                            })}
                                            <p class="text-xs whitespace-pre-wrap break-words">{toast.message}</p>
                                        </div>
                                        {toast
                                            .dismissible
                                            .then(|| {
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="text-current/70 hover:text-current"
                                                        aria-label="Dismiss notification"
                                                        on:click=move |_| {
                                                            set_notifications
                                                                .update(|list| {
                                                                    list.retain(|t| t.id != id)
                                                                });
                                                        }
                                                    >
                                                        <span class="material-symbols-outlined text-[16px]">close</span>
                                                    </button>
                                                }
                                            })}
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()
                }}
            </div>

            <Show when=move || sidebar_open.get()>
                <div
                    aria-hidden="true"
                    class="fixed inset-0 z-40 lg-scrim lg:hidden"
                    on:click=move |_| set_sidebar_open.set(false)
                />
            </Show>

            <div class="hidden lg:flex p-3 pr-0">
                <Sidebar />
            </div>

            <div class=move || {
                if sidebar_open.get() {
                    "lg-mobile-sidebar fixed inset-y-0 left-0 z-50 p-3 transform lg:hidden transition-transform duration-500 [transition-timing-function:var(--lg-ease-spring)] translate-x-0"
                } else {
                    "lg-mobile-sidebar fixed inset-y-0 left-0 z-50 p-3 transform lg:hidden transition-transform duration-500 [transition-timing-function:var(--lg-ease-spring)] -translate-x-[110%]"
                }
            }>
                <Sidebar on_close=Callback::new(move |_| set_sidebar_open.set(false)) />
            </div>

            <main class="flex flex-col flex-1 h-full min-w-0 relative transition-colors duration-300 isolate p-3">
                <Header on_menu_click=Callback::new(move |_| set_sidebar_open.set(true)) />
                <div class=move || {
                    if is_basic_chat.get() {
                        "lg-scroll-region flex-1 overflow-y-auto custom-scrollbar flex flex-col overflow-hidden"
                    } else {
                        "lg-scroll-region flex-1 overflow-y-auto custom-scrollbar px-2 pb-8 pt-4 lg:px-4 lg:pt-5"
                    }
                }>
                    <div
                        class=move || {
                            if is_basic_chat.get() {
                                "flex-1 w-full h-full flex flex-col"
                            } else {
                                "max-w-7xl mx-auto"
                            }
                        }
                    >
                        {children()}
                    </div>
                </div>
            </main>
        </div>
    }
}
