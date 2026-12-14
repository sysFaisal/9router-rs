//! Port statis 1:1 dari `cli-tools/**`: daftar tool, detail tool, dan kartu
//! per-tool yang digabung ke satu file (Claude/Codex/Default/Generic/MITM-link).
//!
//! ponytail: status per tool asal mem-fetch /api/cli-tools/all-statuses — di
//! slice statis status null ("Unknown", sama seperti render awal asal).
//! Kartu Claude/Codex/Generic/Cowork/OpenClaw/Hermes/Droid/Cline/Kilo/
//! DeepSeekTui/Jcode/GrokBuild asal menyimpan/memeriksa CLI lokal lewat API;
//! di sini digabung menjadi kartu statis generik setara (header + not-detected
//! + Base URL/API Key/Model lokal + Manual Config preview + tombol
//! Apply/Reset/Install disabled). Text copy hanya dari data preview lokal.
//! Preset BaseUrl/ApiKey asal memakai localStorage — di slice statis preset
//! hanya state lokal tanpa penyimpanan kredensial.

use leptos::prelude::*;

use super::tools::{
    copy_local, tool_by_id, ToolDef, ToolImage, CLI_TOOLS, MITM_TOOLS, PREVIEW_API_KEY,
    PREVIEW_BASE_URL, PREVIEW_MODELS,
};
use super::{
    provider_icon_src, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Modal, ModalSize, Pad,
};

fn note_style(typ: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match typ {
        "warning" | "cloudCheck" => (
            "border-yellow-500/30 bg-yellow-500/10",
            "warning",
            "text-yellow-500",
            "text-yellow-700 dark:text-yellow-300",
        ),
        "error" => (
            "border-red-500/30 bg-red-500/10",
            "error",
            "text-red-500",
            "text-red-600 dark:text-red-400",
        ),
        _ => (
            "border-blue-500/30 bg-blue-500/10",
            "info",
            "text-blue-500",
            "text-blue-700 dark:text-blue-300",
        ),
    }
}

#[component]
#[allow(non_snake_case)]
fn ToolHeader(
    #[prop(into)] tool: &'static ToolDef,
    #[prop(into)] badge: Option<String>,
    #[prop(into, optional)] badge_class: Option<String>,
) -> impl IntoView {
    let name = tool.name;
    let desc = tool.description;
    let image = tool.image.to_string();
    let color = tool.color;
    let badge_v = badge.map(|b| {
        let cls = badge_class.clone().unwrap_or_else(|| "bg-gray-500/10 text-gray-500".to_string());
        view! { <span class=format!("inline-block mt-1 px-1.5 py-0.5 text-[10px] font-medium rounded-full {cls}")>{b}</span> }
    });
    view! {
        <div class="flex items-center gap-3">
            <div class="size-8 flex items-center justify-center shrink-0">
                <ToolImage src=image alt=name.to_string() />
                <span class="material-symbols-outlined text-[28px]" style=format!("color:{color}")></span>
            </div>
            <div class="min-w-0 flex-1">
                <h3 class="font-medium text-sm truncate">{name}</h3>
                {badge_v}
                <p class="text-xs text-text-muted truncate">{desc}</p>
            </div>
            <span class="material-symbols-outlined text-text-muted text-[18px] shrink-0">"chevron_right"</span>
        </div>
    }
}

/// Port dari `cli-tools/components/ToolSummaryCard.vue`.
#[component]
#[allow(non_snake_case)]
pub(crate) fn ToolSummaryCard(#[prop(into)] tool: &'static ToolDef) -> impl IntoView {
    let (label, cls) = tool.status_label();
    view! {
        <a href=format!("/dashboard/cli-tools/{}", tool.id) class="block">
            <Card pad=Pad::Sm class="h-full overflow-hidden hover:border-brand-500/50 transition-colors cursor-pointer">
                <ToolHeader tool=tool badge=label.to_string() badge_class=cls.to_string() />
            </Card>
        </a>
    }
}

/// Port dari `cli-tools/components/MitmLinkCard.vue`.
#[component]
#[allow(non_snake_case)]
pub(crate) fn MitmLinkCard(#[prop(into)] tool: &'static ToolDef) -> impl IntoView {
    view! {
        <a href="/dashboard/mitm" class="block">
            <Card pad=Pad::Sm class="overflow-hidden hover:border-brand-500/50 transition-colors cursor-pointer">
                <div class="flex items-center justify-between">
                    <div class="flex items-center gap-3">
                        <div class="size-8 flex items-center justify-center shrink-0">
                            <ToolImage src=tool.image.to_string() alt=tool.name.to_string() />
                        </div>
                        <div class="min-w-0">
                            <div class="flex items-center gap-2">
                                <h3 class="font-medium text-sm">{tool.name}</h3>
                                <span class="px-1.5 py-0.5 text-[10px] font-medium bg-purple-500/10 text-purple-600 dark:text-purple-400 rounded-full">"MITM"</span>
                            </div>
                            <p class="text-xs text-text-muted truncate">{tool.description}</p>
                        </div>
                    </div>
                    <span class="material-symbols-outlined text-text-muted text-[20px]">"chevron_right"</span>
                </div>
            </Card>
        </a>
    }
}

/// Port dari `cli-tools/CLIToolsPageClient.vue`.
#[component]
#[allow(non_snake_case)]
pub fn CliToolsPage() -> impl IntoView {
    let regular = CLI_TOOLS
        .iter()
        .map(|t| view! { <ToolSummaryCard tool=t /> })
        .collect_view();
    let mitm = MITM_TOOLS
        .iter()
        .map(|t| view! { <MitmLinkCard tool=t /> })
        .collect_view();
    view! {
        <div class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-1 sm:px-0">
            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">{regular}</div>
            <div class="flex flex-col gap-3 sm:gap-4">
                <div class="flex items-center gap-2 px-1">
                    <span class="material-symbols-outlined text-[18px] text-primary">"security"</span>
                    <h2 class="text-sm font-semibold text-text-main">"MITM Tools"</h2>
                </div>
                <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">{mitm}</div>
            </div>
        </div>
    }
}

#[component]
#[allow(non_snake_case)]
fn FieldRow(
    #[prop(into)] label: String,
    #[prop(into)] value: Signal<String>,
    #[prop(into, optional)] placeholder: String,
    #[prop(default = String::new(), into)] hint_icon: String,
) -> impl IntoView {
    let ph = placeholder;
    let icon_v = (!hint_icon.is_empty()).then(|| view! { <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">{hint_icon}</span> });
    view! {
        <div class="grid gap-1 sm:grid-cols-[9rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">{label}</span>
            {icon_v}
            <input
                type="text"
                placeholder=ph
                prop:value=move || value.get()
                on:input=move |_ev| {
                    // ponytail: input lokal saja; tidak ada PATCH/API.
                }
                class="h-9 min-w-0 flex-1 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
            />
        </div>
    }
}

/// Kartu statis generik setara Claude/Codex/Generic/Cowork/OpenClaw/Hermes/
/// Droid/Cline/Kilo/DeepSeek/Jcode/GrokBuild/Default (digabung).
/// ponytail: kartu per-tool asli memanggil API status/apply/reset/models;
/// slice statis menampilkan status not-detected + field lokal + Manual Config
/// preview dari data lokal; tombol Apply/Reset/Install disabled/no-op.
#[component]
#[allow(non_snake_case)]
pub(crate) fn GenericToolCard(
    #[prop(into)] tool: &'static ToolDef,
    #[prop(default = true)] expanded: bool,
) -> impl IntoView {
    let (open, set_open) = signal(expanded);
    let (show_manual, set_show_manual) = signal(false);
    let (show_guide, set_show_guide) = signal(false);
    let (models_list, set_models_list) = signal(
        PREVIEW_MODELS
            .iter()
            .map(|(id, name, alias)| (id.to_string(), name.to_string(), alias.to_string()))
            .collect::<Vec<_>>(),
    );
    let (models_is_preview, set_models_is_preview) = signal(true);
    // ponytail: kini dari GET /v1/models nyata dengan fallback preview.
    let models_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if models_fired.get_untracked() {
            return;
        }
        models_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/v1/models").await {
                if !v.is_object() {
                    return;
                }
                let Some(items) = v.get("data").and_then(serde_json::Value::as_array) else {
                    return;
                };
                let mut mapped: Vec<(String, String, String)> = Vec::new();
                for item in items {
                    let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    if id.trim().is_empty() {
                        continue;
                    }
                    let alias = item
                        .get("owned_by")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| id.split('/').next().unwrap_or(id).to_string());
                    let name = id
                        .split_once('/')
                        .map(|(_, rest)| rest.to_string())
                        .unwrap_or_else(|| id.to_string());
                    mapped.push((id.to_string(), name, alias));
                }
                if !mapped.is_empty() {
                    set_models_list.set(mapped);
                    set_models_is_preview.set(false);
                }
            }
        });
    });
    let copied = RwSignal::new(None::<String>);
    let (base_url_sig, _set_base_url) = signal(PREVIEW_BASE_URL.to_string());
    let (api_key_sig, _set_api_key) = signal(PREVIEW_API_KEY.to_string());
    let model_sig = signal(
        tool.default_models
            .first()
            .map(|m| format!("{}/{}", "", m.2))
            .unwrap_or_else(|| "provider/model-id".to_string()),
    );
    let model_first = tool
        .default_models
        .first()
        .map(|m| m.2)
        .unwrap_or("provider/model-id");
    let _ = model_sig;
    let model_val = if tool.default_models.is_empty() {
        "provider/model-id".to_string()
    } else {
        model_first.to_string()
    };
    let cmd = if !tool.default_command.is_empty() {
        tool.default_command
    } else {
        tool.id
    };
    let settings = if !tool.settings_file.is_empty() {
        tool.settings_file
    } else {
        "~/.config/9router/config"
    };
    let manual_content = format!(
        "# {name} — manual preview (local only)\n# ponytail: slice statis, tidak menulis file apa pun.\nbase_url = \"{base}\"\napi_key = \"{key}\"\nmodel = \"{model}\"\n",
        name = tool.name,
        base = PREVIEW_BASE_URL,
        key = PREVIEW_API_KEY,
        model = model_val,
    );
    let notes = tool
        .notes
        .iter()
        .map(|n| {
            let (box_cls, icon, icon_cls, text_cls) = note_style(n.typ);
            view! {
                <div class=format!("flex items-start gap-3 p-3 rounded-lg border {box_cls}")>
                    <span class=format!("material-symbols-outlined text-lg {icon_cls}")>{icon}</span>
                    <p class=format!("text-sm {text_cls}")>{n.text}</p>
                </div>
            }
        })
        .collect_view();
    let guide_steps = tool
        .guide_steps
        .iter()
        .map(|s| {
            let copy_id = format!("{}-{}", s.step, s.title);
            let val = tool.replace_vars(s.value);
            let copy_id_now = copy_id.clone();
            let copied_now = move || copied.get().as_deref() == Some(copy_id_now.as_str());
            view! {
                <div class="flex items-start gap-4">
                    <div class="size-8 rounded-full flex items-center justify-center shrink-0 text-sm font-semibold text-white" style=format!("background-color:{}", tool.color)>{s.step}</div>
                    <div class="flex-1 min-w-0">
                        <p class="font-medium text-text-main">{s.title}</p>
                        {(!s.desc.is_empty()).then(|| view! { <p class="text-sm text-text-muted mt-0.5">{s.desc}</p> })}
                        {(s.typ == "apiKeySelector").then(|| view! {
                            <div class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                                <code class="w-full sm:w-auto flex-1 px-3 py-2 bg-bg-secondary rounded-lg text-sm font-mono border border-border truncate">{PREVIEW_API_KEY}</code>
                            </div>
                        })}
                        {(s.typ == "modelSelector").then(|| view! {
                            <div class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                                <input type="text" placeholder="provider/model-id" class="w-full sm:w-auto flex-1 px-3 py-2 bg-bg-secondary rounded-lg text-sm border border-border focus:outline-none focus:ring-1 focus:ring-primary/50" />
                                <button type="button" class="shrink-0 px-3 py-2 rounded-lg border text-sm transition-colors bg-bg-secondary border-border text-text-main hover:border-brand-500 cursor-pointer">"Select Model"</button>
                            </div>
                        })}
                        {(!s.value.is_empty()).then(|| view! {
                            <div class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                                <code class="w-full sm:w-auto flex-1 px-3 py-2 bg-bg-secondary rounded-lg text-sm font-mono border border-border truncate">{val.clone()}</code>
                                {s.copyable.then(|| {
                                    let val2 = val.clone();
                                    view! {
                                        <button type="button" class="shrink-0 px-3 py-2 bg-bg-secondary hover:bg-bg-tertiary rounded-lg border border-border transition-colors" on:click=move |_| copy_local(&val2, copied, &copy_id)>
                                            <span class="material-symbols-outlined text-lg">{move || if copied_now() { "check" } else { "content_copy" }}</span>
                                        </button>
                                    }
                                })}
                            </div>
                        })}
                    </div>
                </div>
            }
        })
        .collect_view();
    let code_block_v = (!tool.code_block.is_empty()).then(|| {
        let code = tool.replace_vars(tool.code_block);
        let () = ();
        view! {
            <div class="mt-2">
                <div class="flex items-center justify-between mb-2">
                    <span class="text-xs text-text-muted uppercase tracking-wide">{tool.code_lang}</span>
                    <button type="button" class="shrink-0 px-3 py-2 bg-bg-secondary hover:bg-bg-tertiary rounded-lg border border-border transition-colors" on:click={
                        let code2 = code.clone();
                        move |_| copy_local(&code2, copied, "codeblock")
                    }>
                        <span class="material-symbols-outlined text-lg">{move || if copied.get().as_deref() == Some("codeblock") { "check" } else { "content_copy" }}</span>
                    </button>
                </div>
                <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre">{code}</pre>
            </div>
        }
    });
    let is_guide = tool.config_type == "guide";
    let not_detected_title = format!("{} not detected locally", tool.name);
    let notes_v = (!tool.notes.is_empty())
        .then(|| view! { <div class="flex flex-col gap-2 mb-4">{notes}</div> }.into_any())
        .unwrap_or_else(|| view! { <span></span> }.into_any());
    let guide_v = is_guide
        .then(|| {
            view! { <div class="flex flex-col gap-4">{guide_steps}{code_block_v}</div> }.into_any()
        })
        .unwrap_or_else(|| view! { <span></span> }.into_any());
    view! {
        <Card pad=Pad::Xs class="overflow-hidden">
            <button type="button" class="flex w-full items-start justify-between gap-3 hover:cursor-pointer sm:items-center text-left" aria-expanded=move || open.get() on:click=move |_| set_open.update(|v| *v = !*v)>
                <div class="flex min-w-0 items-center gap-3">
                    <div class="size-8 flex items-center justify-center shrink-0">
                        <ToolImage src=tool.image.to_string() alt=tool.name.to_string() />
                    </div>
                    <div class="min-w-0">
                        <div class="flex min-w-0 flex-wrap items-center gap-2">
                            <h3 class="font-medium text-sm">{tool.name}</h3>
                            <span class="px-1.5 py-0.5 text-[10px] font-medium bg-yellow-500/10 text-yellow-600 dark:text-yellow-400 rounded-full">"Not configured"</span>
                        </div>
                        <p class="text-xs text-text-muted truncate">{tool.description}</p>
                    </div>
                </div>
                <span class=move || format!("material-symbols-outlined text-text-muted text-[20px] transition-transform {}", if open.get() { "rotate-180" } else { "" })>"expand_more"</span>
            </button>

            <div class="mt-4 pt-4 border-t border-border flex flex-col gap-4" style:display=move || if open.get() { "flex" } else { "none" }>
                    {notes_v}
                    {guide_v}
                    {(!is_guide).then(|| view! {
                        <div class="flex flex-col gap-4">
                            <div class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-yellow-500">"warning"</span>
                                    <div class="flex-1">
                                        <p class="font-medium text-yellow-600 dark:text-yellow-400">{not_detected_title.clone()}</p>
                                        <p class="text-sm text-text-muted">"Manual configuration is still available if 9router is deployed on a remote server."</p>
                                    </div>
                                </div>
                                <div class="flex items-center gap-2 pl-9 flex-wrap">
                                    <Btn variant=BtnVariant::Secondary size=BtnSize::Sm on_click=Callback::new(move |_| set_show_manual.set(true))>
                                        <span class="material-symbols-outlined text-[18px] mr-1">"content_copy"</span>"Manual Config"
                                    </Btn>
                                    <Btn variant=BtnVariant::Outline size=BtnSize::Sm on_click=Callback::new(move |_| set_show_guide.update(|v| *v = !*v))>
                                        <span class="material-symbols-outlined text-[18px] mr-1">"help"</span>{move || if show_guide.get() { "Hide" } else { "How to Install" }}
                                    </Btn>
                                </div>
                            </div>
                            <Show when=move || show_guide.get()>
                                <div class="p-4 bg-surface border border-border rounded-lg">
                                    <h4 class="font-medium mb-3">"Installation Guide"</h4>
                                    <div class="space-y-3 text-sm">
                                        <div>
                                            <p class="text-text-muted mb-1">"Install command:"</p>
                                            <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">{format!("npm install -g {cmd}")}</code>
                                        </div>
                                        <p class="text-text-muted">"After installation, run " <code class="px-1 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">{cmd}</code> " to use the configured model."</p>
                                        {(!tool.docs_url.is_empty()).then(|| view! {
                                            <p class="text-text-muted">"Docs: " <a href=tool.docs_url target="_blank" rel="noreferrer" class="text-primary hover:underline">{tool.docs_url}</a></p>
                                        })}
                                    </div>
                                </div>
                            </Show>
                            <div class="flex flex-col gap-2 px-2 py-2 rounded-lg bg-surface/50 border border-border/50">
                                <FieldRow label="Base URL".to_string() value=base_url_sig placeholder="http://localhost:20128".to_string() hint_icon="arrow_forward".to_string() />
                                <FieldRow label="API Key".to_string() value=api_key_sig placeholder="sk_9router".to_string() hint_icon="arrow_forward".to_string() />
                                <div class="grid gap-1 sm:grid-cols-[9rem_auto_1fr_auto] sm:items-center sm:gap-2">
                                    <span class="text-xs font-medium text-text-muted sm:text-right">"Model"</span>
                                    <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">"arrow_forward"</span>
                                    <input type="text" placeholder="provider/model-id" prop:value=move || model_val.clone() class="h-9 min-w-0 flex-1 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
                                    // ponytail: model picker asal memuat katalog live; slice statis memakai preview lokal, Select Model membuka modal preview saja.
                                    <button type="button" class="h-9 rounded-full px-3 text-xs transition-colors border border-border" on:click=move |_| set_show_manual.set(true)>"Select"</button>
                                </div>
                                <p class="text-[11px] text-text-muted">"Config file: "{settings}</p>
                            </div>
                            <div class="flex flex-wrap items-center gap-2">
                                // ponytail: Apply/Reset asal menulis config CLI lokal lewat API — disabled/no-op di slice statis, tanpa sukses palsu.
                                <Btn disabled=true>"Apply"</Btn>
                                <Btn variant=BtnVariant::Secondary disabled=true>"Reset"</Btn>
                                <Btn variant=BtnVariant::Outline disabled=true icon="content_copy".to_string() on_click=Callback::new(move |_| set_show_manual.set(true))>"Manual Config"</Btn>
                            </div>
                            <div class="flex flex-col gap-1 px-2">
                                <p class="text-[11px] text-text-muted">{move || if models_is_preview.get() { "Available models (preview): ".to_string() } else { "Available models: ".to_string() }}</p>
                                <div class="flex flex-wrap gap-1">
                                    {move || models_list.get().into_iter().map(|m| view! { <code class="px-2 py-0.5 rounded bg-black/5 dark:bg-white/5 font-mono text-[11px]">{m.0.clone()}</code> }).collect_view()}
                                </div>
                            </div>
                        </div>
                    })}
            </div>
            <Modal open=show_manual title="Manual Configuration".to_string() size=ModalSize::Lg on_close=Callback::new(move |_| set_show_manual.set(false))>
                <div class="flex flex-col gap-3">
                    <p class="text-sm text-text-muted">"Copy this preview config into your local file. Writing files is not performed in the static preview."</p>
                    <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre">{manual_content.clone()}</pre>
                    <div class="flex justify-end gap-2">
                        <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_show_manual.set(false))>"Close"</Btn>
                        <Btn on_click=Callback::new({
                            let c = manual_content.clone();
                            move |_| copy_local(&c, copied, "manual")
                        })>"Copy"</Btn>
                    </div>
                </div>
            </Modal>
            <span class="sr-only">{move || copied.get().clone().unwrap_or_default()}</span>
        </Card>
    }
}

/// Port dari `cli-tools/[toolId]/ToolDetailClient.vue`.
#[component]
#[allow(non_snake_case)]
pub fn CliToolDetailPage(#[prop(into, optional)] tool_id: Option<String>) -> impl IntoView {
    // ponytail: routing dinamis toolId dibaca koordinator dari route; tanpa prop -> tampilkan Claude sebagai preview pertama (pola MediaProviderDetail fallback).
    let id = tool_id.clone().unwrap_or_else(|| "claude".to_string());
    let tool = tool_by_id(&id);
    let body = match tool {
        None => view! { <p class="text-sm text-text-muted">"Tool not found or disabled."</p> }
            .into_any(),
        Some(t) => view! {
            <div class="flex flex-col gap-1">
                <h1 class="text-xl font-semibold text-text-main sm:text-2xl">{t.name}</h1>
                <p class="text-sm text-text-muted">{t.description}</p>
            </div>
            <GenericToolCard tool=t expanded=true />
        }
        .into_any(),
    };
    let _ = provider_icon_src("");
    let _ = BadgeVariant::Default;
    view! {
        <div class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:px-0">
            <a href="/dashboard/cli-tools" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary w-fit">
                <span class="material-symbols-outlined text-[18px]">"arrow_back"</span>"Back to CLI Tools"
            </a>
            {body}
        </div>
    }
}
