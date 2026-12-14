//! Port dari `console-log/ConsoleLogClient.vue`.
//!
//! SSE nyata dari GET /api/translator/console-logs/stream (init/lines/clear);
//! tombol Clear memanggil DELETE /api/translator/console-logs lalu mengosongkan
//! tampilan lokal. Gagal stream -> keadaan awal kosong persis asal.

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
    let (logs, set_logs) = signal(Vec::<String>::new());
    let (_connected, set_connected) = signal(false);
    let (clearing, set_clearing) = signal(false);

    leptos::task::spawn_local(async move {
        let result = crate::api::stream_sse("/api/translator/console-logs/stream", move |data| {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else {
                return;
            };
            match v.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                "init" | "lines" => {
                    let key = if v.get("type").and_then(|t| t.as_str()) == Some("init") { "logs" } else { "lines" };
                    if let Some(arr) = v.get(key).and_then(|a| a.as_array()) {
                        let lines: Vec<String> = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
                        set_logs.update(|cur| cur.extend(lines));
                    }
                }
                "clear" => set_logs.set(Vec::new()),
                _ => {}
            }
        })
        .await;
        set_connected.set(result.is_ok());
    });

    let rows = move || {
        logs.get()
            .into_iter()
            .map(|line| {
                let cls = color_for_line(&line);
                view! { <div><span class=cls>{line}</span></div> }
            })
            .collect_view()
    };
    let empty = move || logs.get().is_empty();
    let on_clear = Callback::new(move |_| {
        if clearing.get_untracked() {
            return;
        }
        set_clearing.set(true);
        leptos::task::spawn_local(async move {
            let _ = crate::api::delete_json("/api/translator/console-logs").await;
            set_logs.set(Vec::new());
            set_clearing.set(false);
        });
    });

    view! {
        <div class="">
            <Card>
                <div class="flex items-center justify-end px-4 pt-3 pb-2">
                    <Btn size=BtnSize::Sm variant=BtnVariant::Outline icon="delete".to_string() disabled=move || clearing.get() on_click=on_clear>"Clear"</Btn>
                </div>
                <div
                    role="log"
                    aria-live="polite"
                    class="bg-surface-2 rounded-b-[14px] p-4 text-xs font-mono h-[calc(100dvh-14rem)] min-h-[280px] overflow-y-auto"
                >
                    {move || empty().then(|| view! { <span class="text-text-muted">"No console logs yet."</span> })}
                    {move || (!empty()).then(|| view! { <div class="space-y-0.5">{rows()}</div> })}
                </div>
            </Card>
        </div>
    }
}
