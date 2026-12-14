//! Port statis 1:1 dari `basic-chat/BasicChatPageClient.vue`.
//!
//! ponytail: kirim pesan asal selalu POST streaming ke
//! /api/dashboard/chat/completions — di slice statis tombol kirim dibuat
//! disabled (tidak memanggil API apa pun, tidak menampilkan respons model
//! palsu). Composer/draft lokal boleh diketik; model & history dari konstanta
//! lokal previewProviders/previewSessions (asal: localStorage + /api/providers).
//! Attach gambar lokal dilewati (file input tetap dirender, tanpa FileReader
//! jaringan). Enter-to-send dibuat no-op karena send non-operasional.

use leptos::prelude::*;

use super::{Badge, BadgeVariant, Btn, BtnSize, BtnVariant};

#[derive(Clone)]
struct ChatModel {
    id: &'static str,
    request_model: &'static str,
    name: &'static str,
    provider_id: &'static str,
    provider_name: &'static str,
}

#[derive(Clone)]
struct ChatGroup {
    provider_id: &'static str,
    provider_name: &'static str,
    models: &'static [ChatModel],
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_GROUPS: &[ChatGroup] = &[
    ChatGroup {
        provider_id: "anthropic",
        provider_name: "Anthropic",
        models: &[
            ChatModel {
                id: "cc/claude-sonnet-4-5",
                request_model: "anthropic/claude-sonnet-4-5",
                name: "claude-sonnet-4-5",
                provider_id: "anthropic",
                provider_name: "Anthropic",
            },
            ChatModel {
                id: "cc/claude-opus-4-5",
                request_model: "anthropic/claude-opus-4-5",
                name: "claude-opus-4-5",
                provider_id: "anthropic",
                provider_name: "Anthropic",
            },
            ChatModel {
                id: "cc/claude-haiku-4-5",
                request_model: "anthropic/claude-haiku-4-5",
                name: "claude-haiku-4-5",
                provider_id: "anthropic",
                provider_name: "Anthropic",
            },
        ],
    },
    ChatGroup {
        provider_id: "openai",
        provider_name: "OpenAI (Codex)",
        models: &[
            ChatModel {
                id: "cx/gpt-5",
                request_model: "openai/gpt-5",
                name: "gpt-5",
                provider_id: "openai",
                provider_name: "OpenAI (Codex)",
            },
            ChatModel {
                id: "cx/gpt-5-mini",
                request_model: "openai/gpt-5-mini",
                name: "gpt-5-mini",
                provider_id: "openai",
                provider_name: "OpenAI (Codex)",
            },
        ],
    },
    ChatGroup {
        provider_id: "gemini",
        provider_name: "Gemini",
        models: &[
            ChatModel {
                id: "gm/gemini-2.5-pro",
                request_model: "gemini/gemini-2.5-pro",
                name: "gemini-2.5-pro",
                provider_id: "gemini",
                provider_name: "Gemini",
            },
            ChatModel {
                id: "gm/gemini-2.5-flash",
                request_model: "gemini/gemini-2.5-flash",
                name: "gemini-2.5-flash",
                provider_id: "gemini",
                provider_name: "Gemini",
            },
        ],
    },
    ChatGroup {
        provider_id: "opencode",
        provider_name: "OpenCode Zen",
        models: &[ChatModel {
            id: "oc/mimo-v2.6-flash-free",
            request_model: "opencode/mimo-v2.6-flash-free",
            name: "mimo-v2.6-flash-free",
            provider_id: "opencode",
            provider_name: "OpenCode Zen",
        }],
    },
];

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_SESSIONS: &[(&str, &str, &str, &str, &str)] = &[(
    "session-preview-1",
    "New chat",
    "anthropic",
    "cc/claude-sonnet-4-5",
    "Now",
)];

fn find_model(id: &str) -> Option<ChatModel> {
    PREVIEW_GROUPS
        .iter()
        .flat_map(|g| g.models.iter())
        .find(|m| m.id == id)
        .cloned()
}

/// Port dari `basic-chat/BasicChatPageClient.vue`.
#[component]
#[allow(non_snake_case)]
pub fn BasicChatPage() -> impl IntoView {
    let (model_menu_open, set_model_menu_open) = signal(false);
    let (history_open, set_history_open) = signal(false);
    let (active_model_id, set_active_model_id) = signal("cc/claude-sonnet-4-5".to_string());
    let (active_session, set_active_session) = signal("session-preview-1".to_string());
    let (draft, set_draft) = signal(String::new());
    let sessions = signal(PREVIEW_SESSIONS.to_vec()).0;
    let _ = sessions;
    // ponytail: state loading/streaming/error asal — selalu inert di slice statis (tanpa pemanggilan API/stream).
    let load_error = "";
    let is_sending = false;

    let active_model = move || find_model(&active_model_id.get());
    let model_label = move || {
        active_model()
            .map(|m| m.name.to_string())
            .unwrap_or_else(|| "Select model".to_string())
    };
    let model_sub = move || {
        active_model()
            .map(|m| m.request_model.to_string())
            .unwrap_or_else(|| "Choose from connected providers".to_string())
    };
    let active_name = move || {
        active_model()
            .map(|m| m.name.to_string())
            .unwrap_or_else(|| "No model".to_string())
    };

    let groups_div = {
        let set_active_model_id = set_active_model_id;
        let set_model_menu_open = set_model_menu_open;
        PREVIEW_GROUPS
            .iter()
            .map(|g| {
                let models = g
                    .models
                    .iter()
                    .map(|m| {
                        let mid = m.id;
                        let name = m.name;
                        let req = m.request_model;
                        view! {
                            <button type="button" class=move || format!("rounded-[14px] border px-3 py-3 text-left transition {}", if active_model_id.get() == mid { "border-primary/40 bg-primary/10" } else { "border-border bg-surface-2 hover:bg-surface-2" }) on:click=move |_| {
                                set_active_model_id.set(mid.to_string());
                                set_model_menu_open.set(false);
                            }>
                                <div class="flex items-start justify-between gap-3">
                                    <div class="min-w-0">
                                        <p class="truncate text-sm font-medium text-text-main">{name}</p>
                                        <p class="truncate text-[11px] text-text-muted">{req}</p>
                                    </div>
                                    <span>" "</span>
                                </div>
                            </button>
                        }
                        .into_any()
                    })
                    .collect_view();
                view! {
                    <div class="mb-2 rounded-[16px] border border-border bg-surface-2 p-2">
                        <div class="flex items-center justify-between px-2 py-2">
                            <p class="text-sm font-semibold text-text-main">{g.provider_name}</p>
                            <Badge variant=BadgeVariant::Default>{g.models.len().to_string()}</Badge>
                        </div>
                        <div class="grid gap-2 sm:grid-cols-2">{models}</div>
                    </div>
                }
                .into_any()
            })
            .collect_view()
    };

    let history_div = {
        let set_active_session = set_active_session;
        let set_active_model_id = set_active_model_id;
        let set_history_open = set_history_open;
        PREVIEW_SESSIONS
            .iter()
            .map(|(id, title, _pid, _mid, when)| {
                let sid = *id;
                let mid = *_mid;
                let title_v = *title;
                let when_v = *when;
                view! {
                    <button type="button" class=move || format!("w-full rounded-[16px] border px-3 py-3 text-left transition {}", if active_session.get() == sid { "border-primary/40 bg-primary/10" } else { "border-border bg-surface-2 hover:bg-surface-2" }) on:click=move |_| {
                        set_active_session.set(sid.to_string());
                        set_active_model_id.set(mid.to_string());
                        set_history_open.set(false);
                    }>
                        <div class="flex items-start justify-between gap-3">
                            <div class="min-w-0 flex-1">
                                <p class="truncate text-sm font-medium text-text-main">{title_v}</p>
                                <p class="mt-1 truncate text-xs text-text-muted">{title_v}</p>
                            </div>
                            <span class="text-[10px] text-text-muted shrink-0">{when_v}</span>
                        </div>
                    </button>
                }
                .into_any()
            })
            .collect_view()
    };

    view! {
        <div class="relative flex-1 flex flex-col h-full min-h-0 min-w-0 bg-bg text-text-main overflow-hidden">
            <div class="relative mx-auto flex flex-1 h-full min-h-0 w-full max-w-4xl flex-col">
                <div class="flex shrink-0 items-center justify-between gap-3 px-4 py-3 lg:px-6">
                    <div class="relative">
                        <button type="button" aria-expanded=move || model_menu_open.get().to_string() aria-haspopup="menu" aria-controls="chat-model-menu" class="flex items-center gap-3 rounded-2xl border border-border bg-surface-2 px-4 py-3 text-left transition hover:bg-surface-3" on:click=move |_| set_model_menu_open.update(|v| *v = !*v)>
                            <div class="min-w-0">
                                <div class="flex items-center gap-2">
                                    <span class="text-sm font-semibold text-text-main">{model_label}</span>
                                    <span class="material-symbols-outlined text-[18px] text-text-muted">"expand_more"</span>
                                </div>
                                <p class="truncate text-xs text-text-muted">{model_sub}</p>
                            </div>
                        </button>
                        <div id="chat-model-menu" role="menu" class="absolute left-0 top-[calc(100%+10px)] z-30 w-[min(520px,calc(100vw-2rem))] overflow-hidden rounded-[20px] border border-border bg-surface shadow-[var(--lg-shadow)]" style:display=move || if model_menu_open.get() { "block" } else { "none" }>
                            <div class="border-b border-border px-4 py-3">
                                <p class="text-xs uppercase tracking-[0.22em] text-text-muted">"Models"</p>
                                <p class="text-sm text-text-muted">"Only from connected providers"</p>
                            </div>
                            <div class="max-h-[60vh] overflow-y-auto p-2 custom-scrollbar">{groups_div}</div>
                        </div>
                    </div>
                    <div class="flex items-center gap-2">
                        <button type="button" aria-expanded=move || history_open.get().to_string() aria-haspopup="dialog" aria-controls="chat-history-menu" class="rounded-2xl border border-border bg-surface-2 px-4 py-3 text-sm text-text-main transition hover:bg-surface-3" on:click=move |_| set_history_open.update(|v| *v = !*v)>"History"</button>
                        // ponytail: delete chat asal hanya state lokal; slice statis tombol Clear mengikuti asal (disabled bila tidak ada sesi aktif) — di sini selalu ada sesi preview sehingga tidak disabled, aksi hanya menutup history (tanpa penghapusan palsu tersimpan).
                        <Btn variant=BtnVariant::Ghost size=BtnSize::Sm icon="delete".to_string() on_click=Callback::new(move |_| set_history_open.set(false))>"Clear"</Btn>
                    </div>
                </div>

                <div id="chat-history-menu" role="dialog" aria-label="Recent chats" class="absolute right-4 top-[72px] z-20 w-[min(360px,calc(100vw-2rem))] rounded-[20px] border border-border bg-surface p-2 shadow-[var(--lg-shadow)] lg:right-6" style:display=move || if history_open.get() { "block" } else { "none" }>
                    <div class="px-3 py-2"><p class="text-xs uppercase tracking-[0.22em] text-text-muted">"Recent chats"</p></div>
                    <div class="max-h-[48vh] space-y-2 overflow-y-auto p-1 custom-scrollbar">{history_div}</div>
                </div>

                {(!load_error.is_empty()).then(|| view! {
                    <div class="mt-4 rounded-[18px] border border-rose-500/20 bg-rose-500/10 px-4 py-3 text-rose-100">
                        <div class="flex items-start gap-3">
                            <span class="material-symbols-outlined text-[20px]">"error"</span>
                            <p class="text-sm leading-6">{load_error}</p>
                        </div>
                    </div>
                })}

                <div class="flex flex-1 flex-col min-h-0">
                    <div class="flex-1 overflow-y-auto py-4 custom-scrollbar">
                        <div class="flex min-h-[50vh] items-center justify-center px-4 text-center">
                            <div class="max-w-xl space-y-4">
                                <div class="mx-auto flex size-16 items-center justify-center rounded-[20px] border border-border bg-surface-2 text-text-main">
                                    <span class="material-symbols-outlined text-[30px]">"chat"</span>
                                </div>
                                <div class="space-y-2">
                                    <h2 class="text-2xl font-semibold text-text-main">"Start a conversation"</h2>
                                    <p class="text-sm leading-6 text-text-main/60">"Simple chat interface to interact with any AI model from connected providers. Select a model and start chatting!"</p>
                                </div>
                            </div>
                        </div>
                    </div>
                    <div class="shrink-0 pt-2">
                        <div class="mx-auto w-full max-w-3xl px-4 pb-2">
                            <div class="rounded-[26px] bg-surface-2 px-3 pt-3 pb-2 shadow-[var(--lg-shadow)] ring-1 ring-border">
                                <textarea prop:value=move || draft.get() on:input=move |ev| set_draft.set(event_target_value(&ev)) placeholder="Message AI" rows="1" class="w-full resize-none bg-transparent px-2 text-[15px] leading-6 text-text-main outline-none placeholder:text-text-muted custom-scrollbar max-h-[25vh] overflow-y-auto"></textarea>
                                <div class="mt-2 flex items-center justify-between gap-3">
                                    <div class="flex items-center gap-2">
                                        // ponytail: attach asal membaca FileReader lokal; slice statis tombol attach tetap dirender tanpa membaca file (tidak ada jaringan).
                                        <button type="button" aria-label="Attach files" class="p-2 text-text-muted hover:text-text-main transition rounded-full hover:bg-surface-2">
                                            <span class="material-symbols-outlined text-[20px]">"attach_file"</span>
                                        </button>
                                        <input type="file" accept="image/*" multiple class="hidden" />
                                        <span class="text-xs font-medium text-text-muted truncate max-w-[120px]">{active_name}</span>
                                    </div>
                                    <div class="flex items-center gap-2">
                                        {is_sending.then(|| view! {
                                            <button type="button" aria-label="Stop generating" disabled class="p-2 text-text-main bg-surface-2 hover:bg-surface-3 transition rounded-full h-8 w-8 flex items-center justify-center">
                                                <span class="material-symbols-outlined text-[16px]">"stop"</span>
                                            </button>
                                        })}
                                        // ponytail: kirim asal selalu memanggil API streaming — disabled/no-op di slice statis, tanpa respons palsu.
                                        <button type="button" aria-label="Send message" disabled title="Kirim pesan belum tersedia di preview statis" class="h-8 w-8 rounded-full flex items-center justify-center transition bg-surface-2 text-text-muted cursor-not-allowed">
                                            <span class="material-symbols-outlined text-[16px]">"arrow_upward"</span>
                                        </button>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>
                    <p class="mx-auto mt-2 max-w-3xl px-4 pb-4 text-center text-[11px] text-text-muted">"Model list is filtered from connected providers."</p>
                </div>
            </div>
        </div>
    }
}
