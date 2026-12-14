//! Port statis 1:1 dari `translator/page.vue` (Translator Debug).
//!
//! ponytail: editor Monaco asal belum terport — diganti tampilan statis setara
//! (nomor baris + pre readonly, tinggi 400px). Load/Translate/Send asal memanggil
//! `/api/translator/*` dibuat disabled/no-op tanpa toast sukses palsu; meta
//! provider/model dari `previewMeta` lokal. Format/Copy adalah operasi lokal murni
//! (JSON pretty-print / clipboard), bukan jaringan.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{Btn, BtnSize, BtnVariant, Card, Pad};

#[derive(Clone, Copy)]
struct Step {
    id: i32,
    label: &'static str,
    file: &'static str,
    lang: &'static str,
    desc: &'static str,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const STEPS: &[Step] = &[
    Step { id: 1, label: "Client Request", file: "1_req_client.json", lang: "json", desc: "Raw request from client" },
    Step { id: 2, label: "Source Body", file: "2_req_source.json", lang: "json", desc: "After initial conversion" },
    Step { id: 3, label: "OpenAI Intermediate", file: "3_req_openai.json", lang: "json", desc: "source → openai" },
    Step { id: 4, label: "Target Request", file: "4_req_target.json", lang: "json", desc: "openai → target + URL + headers" },
    Step { id: 5, label: "Provider Response", file: "5_res_provider.txt", lang: "text", desc: "Raw SSE from provider" },
    Step { id: 6, label: "OpenAI Response", file: "6_res_openai.txt", lang: "text", desc: "target → openai (response)" },
    Step { id: 7, label: "Client Response", file: "7_res_client.txt", lang: "text", desc: "Final response to client" },
];

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_META: (&str, &str, &str, &str) = ("preview-provider", "preview-model", "openai", "preview-provider");

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_CONTENTS: &[(&str, &str)] = &[
    ("1", r#"{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}"#),
    ("2", r#"{"timestamp":"preview","headers":{},"body":{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}}"#),
    ("3", r#"{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}"#),
    ("4", r#"{"provider":"preview-provider","model":"preview-model","body":{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}}"#),
    ("5", "data: preview provider response"),
    ("6", "data: preview openai response"),
    ("7", "preview client response"),
];

fn get_action(step_id: i32) -> Option<(&'static str, &'static str)> {
    match step_id {
        1 => Some(("→ OpenAI", "arrow_forward")),
        3 => Some(("→ Target", "arrow_forward")),
        4 => Some(("Send", "send")),
        _ => None,
    }
}

fn line_numbers(content: &str) -> String {
    let n = content.split('\n').count().max(1);
    (1..=n).map(|i| i.to_string()).collect::<Vec<_>>().join("\n")
}

// ponytail: pretty-print JSON lokal setara handleFormat asal; bukan panggilan API.
fn format_json(content: &str) -> String {
    // Tanpa dependency JSON: indent sederhana per baris tidak aman untuk string; pakai
    // pendekatan token-level minimal (Vue asal memakai JSON.parse/stringify). Untuk
    // konten preview satu baris, hasilkan indentasi 2 spasi per level.
    let mut out = String::new();
    let mut depth: i32 = 0;
    let mut in_str = false;
    let mut esc = false;
    let chars: Vec<char> = content.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
            }
            '{' | '[' => {
                depth += 1;
                out.push(c);
                // prettier: newline + indent untuk isi berikutnya (kecuali langsung tutup)
                let next = chars.get(i + 1).copied();
                if next != Some('}') && next != Some(']') {
                    out.push('\n');
                    out.push_str(&"  ".repeat(depth.max(0) as usize));
                }
            }
            '}' | ']' => {
                depth -= 1;
                let prev = if i == 0 { None } else { Some(chars[i - 1]) };
                if prev != Some('{') && prev != Some('[') {
                    out.push('\n');
                    out.push_str(&"  ".repeat(depth.max(0) as usize));
                }
                out.push(c);
            }
            ',' => {
                out.push(c);
                out.push('\n');
                out.push_str(&"  ".repeat(depth.max(0) as usize));
            }
            ':' => {
                out.push_str(": ");
            }
            c if c.is_whitespace() => {}
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

#[component]
pub fn TranslatorPage() -> impl IntoView {
    let (provider, model, source_format, target_format) = PREVIEW_META;
    let (contents, set_contents) = signal(
        PREVIEW_CONTENTS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>(),
    );
    let (expanded, set_expanded) = signal(vec!["1".to_string()]);
    let copied = RwSignal::new(None::<String>);

    let content_of = move |id: &str| -> String {
        contents.with(|cs| cs.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).unwrap_or_default())
    };

    view! {
        <div class="p-8 space-y-3">
            <div class="flex items-center justify-between mb-2">
                <div>
                    <h1 class="text-2xl font-bold text-text-main">"Translator Debug"</h1>
                    <p class="text-sm text-text-muted mt-1">"Replay request flow — matches log files"</p>
                </div>
                <div class="flex items-center gap-2 flex-wrap justify-end">
                    <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-blue-500/10 text-blue-500">
                        <span class="text-text-muted/70 font-sans text-[10px]">"src:"</span>
                        {source_format}
                    </span>
                    <span class="material-symbols-outlined text-text-muted text-[14px]">"arrow_forward"</span>
                    <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-orange-500/10 text-orange-500">
                        <span class="text-text-muted/70 font-sans text-[10px]">"dst:"</span>
                        {target_format}
                    </span>
                    <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-green-500/10 text-green-600 dark:text-green-400">
                        <span class="text-text-muted/70 font-sans text-[10px]">"provider:"</span>
                        {provider}
                    </span>
                    <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-purple-500/10 text-purple-500">
                        <span class="text-text-muted/70 font-sans text-[10px]">"model:"</span>
                        {model}
                    </span>
                </div>
            </div>

            {STEPS.iter().map(|step| {
                let id_str = step.id.to_string();
                let id_key = id_str.clone();
                let id_copy = id_str.clone();
                let id_fmt = id_str.clone();
                let id_tgl = id_str.clone();
                let id_tgl_aria = id_tgl.clone();
                let id_tgl_icon = id_tgl.clone();
                let id_key_btn = id_str.clone();
                let id_key_panel = id_str.clone();
                let action = get_action(step.id);
                let data_lang = if step.lang == "text" { "plaintext" } else { "json" };
                view! {
                    <Card pad=Pad::None>
                        <div class="p-4 space-y-3">
                            <div class="flex items-center justify-between">
                                <button
                                    type="button"
                                    aria-expanded=move || expanded.with(|e| e.contains(&id_tgl_aria))
                                    class="flex items-center gap-2 flex-1 text-left group"
                                    on:click={
                                        let id_tgl2 = id_tgl.clone();
                                        move |_| {
                                            set_expanded.update(|e| {
                                                if e.contains(&id_tgl2) {
                                                    e.retain(|x| x != &id_tgl2);
                                                } else {
                                                    e.push(id_tgl2.clone());
                                                }
                                            });
                                        }
                                    }
                                >
                                    <span class="material-symbols-outlined text-[20px] text-text-muted group-hover:text-primary transition-colors">
                                        {move || if expanded.with(|e| e.contains(&id_tgl_icon)) { "expand_more" } else { "chevron_right" }}
                                    </span>
                                    <span class="text-xs font-mono text-text-muted w-4">{step.id.to_string()}</span>
                                    <h3 class="text-sm font-semibold text-text-main">{step.label}</h3>
                                    <span class="text-xs text-text-muted font-mono">{step.file}</span>
                                    {move || {
                                        let c = content_of(&id_key);
                                        if !c.is_empty() {
                                            Some(view! { <span class="text-xs text-green-600 dark:text-green-400">{format!("({} chars)", c.chars().count())}</span> })
                                        } else { None }
                                    }}
                                </button>
                                <div class="flex gap-1 shrink-0">
                                    {move || {
                                        if expanded.with(|e| e.contains(&id_key_btn)) {
                                            None
                                        } else {
                                            let mut v = Vec::new();
                                            v.push(view! {
                                                <Btn size=BtnSize::Sm variant=BtnVariant::Ghost icon="folder_open".to_string() disabled=true>{format!("Load {}", step.label)}</Btn>
                                            }.into_any());
                                            if let Some((label, icon)) = action {
                                                v.push(view! {
                                                    <Btn size=BtnSize::Sm icon=icon.to_string() disabled=true>{label}</Btn>
                                                }.into_any());
                                            }
                                            Some(v.into_iter().collect_view())
                                        }
                                    }}
                                </div>
                            </div>

                            {move || {
                                if !expanded.with(|e| e.contains(&id_key_panel.clone())) {
                                    None
                                } else {
                                    let id_k = id_key_panel.clone();
                                    let id_c = id_copy.clone();
                                    let id_f = id_fmt.clone();
                                    let content = content_of(&id_key_panel);
                                    let lines = line_numbers(&content);
                                    let action_btn = action.map(|(label, icon)| {
                                        view! { <Btn size=BtnSize::Sm icon=icon.to_string() disabled=true>{label}</Btn> }
                                    });
                                    Some(view! {
                                        <div class="border border-border rounded-lg overflow-hidden">
                                            <div class="flex h-[400px] overflow-auto bg-surface-2 font-mono text-xs leading-5">
                                                <pre aria-hidden="true" class="shrink-0 select-none overflow-hidden px-3 py-2 text-right text-text-muted whitespace-pre">{lines}</pre>
                                                <pre data-language=data_lang class="flex-1 overflow-hidden px-2 py-2 text-text-main whitespace-pre">{move || content_of(&id_k)}</pre>
                                            </div>
                                        </div>
                                        <div class="flex gap-2 flex-wrap">
                                            <Btn size=BtnSize::Sm variant=BtnVariant::Outline icon="folder_open".to_string() disabled=true>"Load"</Btn>
                                            <Btn
                                                size=BtnSize::Sm
                                                variant=BtnVariant::Outline
                                                icon="data_object".to_string()
                                                on_click=Callback::new({
                                                    let id_f2 = id_f.clone();
                                                    move |_| {
                                                        let cur = content_of(&id_f2);
                                                        if cur.trim_start().starts_with('{') || cur.trim_start().starts_with('[') {
                                                            let pretty = format_json(&cur);
                                                            set_contents.update(|cs| {
                                                                for (k, v) in cs.iter_mut() {
                                                                    if *k == id_f2 { *v = pretty.clone(); }
                                                                }
                                                            });
                                                        }
                                                    }
                                                })
                                            >
                                                "Format"
                                            </Btn>
                                            <Btn
                                                size=BtnSize::Sm
                                                variant=BtnVariant::Outline
                                                icon="content_copy".to_string()
                                                on_click=Callback::new({
                                                    let id_c2 = id_c.clone();
                                                    let copied_signal = copied;
                                                    move |_| {
                                                        let cur = content_of(&id_c2);
                                                        if !cur.is_empty() {
                                                            copy_local(&cur, copied_signal, &format!("translator-step-{}", id_c2));
                                                        }
                                                    }
                                                })
                                            >
                                                {move || if copied.with(|c| c.as_deref() == Some(format!("translator-step-{}", id_c).as_str())) { "Copied" } else { "Copy" }}
                                            </Btn>
                                            {action_btn}
                                        </div>
                                    }.into_any())
                                }
                            }}
                        </div>
                    </Card>
                }
            }).collect_view()}
        </div>
    }
}
