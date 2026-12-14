//! Port statis 1:1 dari `console-log/ConsoleLogClient.vue`.
//!
//! ponytail: stream asal (/api/translator/console-logs/stream) dan tombol Clear
//! asal (DELETE /api/translator/console-logs) dibuat inert di slice statis:
//! tidak ada koneksi, tidak ada polling, logs tetap [] sehingga keadaan awal
//! tampil "No console logs yet." persis asal; Clear disabled/no-op.

use leptos::prelude::*;

use super::{Btn, BtnSize, BtnVariant, Card};

const LOG_LEVEL_COLORS: &[(&str, &str)] = &[
    ("LOG", "text-green-600 dark:text-green-400"),
    ("INFO", "text-blue-700 dark:text-blue-400"),
    ("WARN", "text-amber-700 dark:text-amber-400"),
    ("ERROR", "text-red-700 dark:text-red-400"),
    ("DEBUG", "text-purple-700 dark:text-purple-400"),
];

fn color_for_line(line: &str) -> &'static str {
    // ponytail: logika asal mengambil tag kedua `match[1]`; dipertahankan untuk preview lokal.
    let mut found: Option<&str> = None;
    let mut count = 0;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(end) = line[i..].find(']') {
                count += 1;
                if count == 2 {
                    found = Some(&line[i + 1..i + end]);
                    break;
                }
                i += end + 1;
                continue;
            }
        }
        i += 1;
    }
    let tag = found.unwrap_or("");
    LOG_LEVEL_COLORS
        .iter()
        .find(|(k, _)| *k == tag)
        .map(|(_, v)| *v)
        .unwrap_or("text-green-600 dark:text-green-400")
}

/// Port dari `console-log/ConsoleLogClient.vue`.
#[component]
#[allow(non_snake_case)]
pub fn ConsoleLogPage() -> impl IntoView {
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    let preview_logs: &[&str] = &[];
    let logs = signal(preview_logs.to_vec()).0;
    let _connected = signal(false).0;
    let rows = logs
        .get()
        .into_iter()
        .map(|line| {
            let cls = color_for_line(line);
            view! { <div><span class=cls>{line.to_string()}</span></div> }
        })
        .collect_view();
    let empty = logs.get().is_empty();
    view! {
        <div class="">
            <Card>
                <div class="flex items-center justify-end px-4 pt-3 pb-2">
                    // ponytail: Clear asal memanggil DELETE /api/translator/console-logs — disabled/no-op di slice statis, tanpa sukses palsu.
                    <Btn size=BtnSize::Sm variant=BtnVariant::Outline icon="delete".to_string() disabled=true>"Clear"</Btn>
                </div>
                <div
                    role="log"
                    aria-live="polite"
                    class="bg-surface-2 rounded-b-[14px] p-4 text-xs font-mono h-[calc(100dvh-14rem)] min-h-[280px] overflow-y-auto"
                >
                    {empty.then(|| view! { <span class="text-text-muted">"No console logs yet."</span> })}
                    {(!empty).then(|| view! { <div class="space-y-0.5">{rows}</div> })}
                </div>
            </Card>
        </div>
    }
}
