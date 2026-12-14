// ponytail: port 1:1 dari src/shared/components/Pagination.vue. Kontrol lokal murni: `on_page_change`/`on_page_size_change` (Callback<i64>) setara emit page-change/page-size-change Vue; pemakaian Button shared L1 belum terpasang di mod.rs saat file ini ditulis, jadi tombol paginasi dirender lokal setara kelas Button.vue (variant/size) agar file ini mandiri — ganti dengan `super::button::Button` saat koordinator menyelaraskan. Selector baris selalu tampil seperti Vue saat ini (ponytail asal: listener tidak terdeteksi andal).
use leptos::prelude::*;

const PAGE_SIZE_OPTIONS: &[i64] = &[10, 20, 50];

fn page_numbers(current_page: i64, total_pages: i64) -> Vec<i64> {
    let show_max = 5;
    let mut start = (current_page - 2).max(1);
    let end = total_pages.min(start + show_max - 1);
    if end - start + 1 < show_max {
        start = (end - show_max + 1).max(1);
    }
    (start..=end).collect()
}

/// Port Pagination.vue: ringkasan jumlah item, selector `Rows:`, dan navigasi halaman.
///
/// Nilai dibaca dari signal props; perubahan dilaporkan lewat callback
/// `on_page_change`/`on_page_size_change`. Caller yang menulis signal.
#[component]
pub fn Pagination(
    /// Halaman aktif (1-based).
    #[prop(into)]
    current_page: Signal<i64>,
    /// Jumlah baris per halaman.
    #[prop(into)]
    page_size: Signal<i64>,
    /// Total seluruh item.
    #[prop(into)]
    total_items: Signal<i64>,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Dipanggil dengan halaman berikutnya (setara emit `page-change` + `update:currentPage`).
    #[prop(optional, into)]
    on_page_change: Option<Callback<i64>>,
    /// Dipanggil dengan ukuran baris berikutnya (setara emit `page-size-change` + `update:pageSize`).
    #[prop(optional, into)]
    on_page_size_change: Option<Callback<i64>>,
) -> impl IntoView {
    let go_page = on_page_change;
    let go_size = on_page_size_change;

    view! {
        <div class=format!(
            "flex flex-col sm:flex-row items-center justify-between gap-4 py-4 px-2{}",
            class
                .as_deref()
                .map(|c| format!(" {c}"))
                .unwrap_or_default(),
        )>
            {move || {
                (total_items.get() > 0).then(|| {
                    let start_item = (current_page.get() - 1) * page_size.get() + 1;
                    let end_item = (current_page.get() * page_size.get()).min(total_items.get());
                    view! {
                        <div class="text-sm text-text-muted">
                            "Showing "
                            <span class="font-medium text-text-main">{start_item}</span>
                            " to "
                            <span class="font-medium text-text-main">{end_item}</span>
                            " of "
                            <span class="font-medium text-text-main">{total_items.get()}</span>
                            " results"
                        </div>
                    }
                })
            }}
            <div class="flex flex-wrap items-center justify-center gap-2 sm:gap-4">
                <div class="flex items-center gap-2">
                    <span class="text-sm text-text-muted">"Rows:"</span>
                    <select
                        aria-label="Rows per page"
                        prop:value=move || page_size.get().to_string()
                        class="h-9 px-3 rounded-full lg-inset text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/20 cursor-pointer"
                        style="color-scheme: auto"
                        on:change=move |ev| {
                            let size = event_target_value(&ev).parse::<i64>().unwrap_or_default();
                            if let Some(cb) = go_size {
                                cb.run(size);
                            }
                        }
                    >
                        {PAGE_SIZE_OPTIONS
                            .iter()
                            .map(|size| view! { <option value=size.to_string()>{size.to_string()}</option> })
                            .collect_view()}
                    </select>
                </div>
                {move || {
                    // ponytail: baca current_page ter-track agar jendela halaman + target prev/next dibuat ulang tiap ganti halaman.
                    let _current = current_page.get();
                    let total_pages = if page_size.get() > 0 {
                        (total_items.get() + page_size.get() - 1) / page_size.get()
                    } else {
                        0
                    };
                    (total_pages > 1).then(|| {
                        paginate_view(current_page, total_pages, go_page)
                    })
                }}
            </div>
        </div>
    }
}

fn paginate_view(
    current_page: Signal<i64>,
    total_pages: i64,
    go_page: Option<Callback<i64>>,
) -> impl IntoView {
    let pages = page_numbers(current_page.get_untracked(), total_pages);
    let first_page = pages.first().copied().unwrap_or(1);
    let last_page = pages.last().copied().unwrap_or(0);
    let show_first = first_page > 1;
    let show_ellipsis_start = first_page > 2;
    let show_last = last_page < total_pages;
    let show_ellipsis_end = last_page < total_pages - 1;

    let prev_click = go_page;
    let next_click = go_page;

    let page_buttons = pages
        .into_iter()
        .map(|page| {
            let page_click = go_page;
            let is_current = move || current_page.get() == page;
            view! {
                <button
                    type="button"
                    aria-current=move || is_current().then_some("page")
                    class=move || {
                        let variant = if is_current() {
                            "bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted"
                        } else {
                            "text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main"
                        };
                        let visibility = if is_current() {
                            "inline-flex"
                        } else {
                            "hidden sm:inline-flex"
                        };
                        format!(
                            "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 {variant} h-7 px-3 text-xs rounded-full w-9 px-0 {visibility}"
                        )
                    }
                    on:click=move |_| {
                        if let Some(cb) = page_click {
                            cb.run(page);
                        }
                    }
                >
                    {page.to_string()}
                </button>
            }
        })
        .collect_view();

    view! {
        <div class="flex items-center gap-1">
            <button
                type="button"
                aria-label="Previous page"
                disabled=move || current_page.get() == 1
                class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05] h-7 px-3 text-xs rounded-full w-9 px-0"
                on:click=move |_| {
                    if let Some(cb) = prev_click {
                        cb.run(current_page.get_untracked() - 1);
                    }
                }
            >
                <span aria-hidden="true" class="material-symbols-outlined text-[18px]">"chevron_left"</span>
            </button>
            {show_first.then(|| {
                let first_click = go_page;
                view! {
                    <button
                        type="button"
                        class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main h-7 px-3 text-xs rounded-full w-9 px-0 hidden sm:inline-flex"
                        on:click=move |_| {
                            if let Some(cb) = first_click {
                                cb.run(1);
                            }
                        }
                    >
                        "1"
                    </button>
                    {show_ellipsis_start.then(|| {
                        view! { <span class="text-text-muted px-1 hidden sm:inline">"..."</span> }
                    })}
                }
            })}
            {page_buttons}
            {show_last.then(|| {
                let last_click = go_page;
                view! {
                    {show_ellipsis_end.then(|| {
                        view! { <span class="text-text-muted px-1 hidden sm:inline">"..."</span> }
                    })}
                    <button
                        type="button"
                        class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main h-7 px-3 text-xs rounded-full w-9 px-0 hidden sm:inline-flex"
                        on:click=move |_| {
                            if let Some(cb) = last_click {
                                cb.run(total_pages);
                            }
                        }
                    >
                        {total_pages.to_string()}
                    </button>
                }
            })}
            <button
                type="button"
                aria-label="Next page"
                disabled=move || current_page.get() >= total_pages
                class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05] h-7 px-3 text-xs rounded-full w-9 px-0"
                on:click=move |_| {
                    if let Some(cb) = next_click {
                        cb.run(current_page.get_untracked() + 1);
                    }
                }
            >
                <span aria-hidden="true" class="material-symbols-outlined text-[18px]">"chevron_right"</span>
            </button>
        </div>
    }
}
