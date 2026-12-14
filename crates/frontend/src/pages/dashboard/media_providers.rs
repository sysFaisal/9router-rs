//! Port statis 1:1 dari `media-providers/**`: daftar per-kind, web, combo,
//! detail provider, dan example cards (Embedding/TTS/STT/Generic digabung).
//!
//! ponytail: stats connections kini dari GET /api/connections nyata dengan fallback konstanta; combos/custom nodes tetap konstanta lokal, toggle
//! hanya state lokal; tombol API (Create Combo/Delete/Edit/Add Provider)
//! disabled no-op. Example cards: Run disabled, Copy hanya menyalin curl/
//! body preview lokal ke clipboard (tanpa jaringan, tanpa sukses palsu selain
//! ikon check lokal). AddCustomEmbedding/ProviderInfo/NoAuthProxy/Connections/
//! Models cards shared asal tidak diport penuh — dirender setara ringkas
//! (panel info/proxy/connection preview statis).

use std::collections::HashMap;

use leptos::prelude::*;

use super::tools::{
    copy_local, media_kind_by_id, media_provider_by_id, MediaProvider, MEDIA_KINDS, MEDIA_PROVIDERS,
};
use super::{
    icon_bg, provider_icon_src, Badge, BadgeVariant, Btn, BtnSize, BtnVariant, Card, Modal,
    ModalSize, Pad, ProviderIconImg, TextInput, ToggleBtn,
};

type ConnMap = HashMap<String, Vec<(String, String, bool)>>;

fn non_empty(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::String(s) => !s.trim().is_empty(),
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

// ponytail: status diturunkan persis seperti providers.rs dari testStatus/lastError/errorCode.
fn conn_map_from_api(items: &[serde_json::Value]) -> ConnMap {
    let mut map: ConnMap = HashMap::new();
    for v in items {
        let Some(provider) = v.get("provider").and_then(serde_json::Value::as_str).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(id) = v.get("id").and_then(serde_json::Value::as_str).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let status = if v.get("lastError").is_some_and(non_empty)
            || v.get("errorCode").is_some_and(non_empty)
            || matches!(v.get("testStatus").and_then(serde_json::Value::as_str), Some(s) if matches!(s.to_lowercase().as_str(), "error" | "expired" | "unavailable"))
        {
            "error".to_string()
        } else {
            "active".to_string()
        };
        let active = v.get("isActive").and_then(serde_json::Value::as_bool).unwrap_or(true);
        map.entry(provider.to_string()).or_default().push((id.to_string(), status, active));
    }
    map
}

fn effective_stats(
    p: &MediaProvider,
    api_conns: Option<&Vec<(String, String, bool)>>,
    disabled: &dyn Fn(&str) -> bool,
) -> (i64, i64, i64, bool) {
    let mut connected = 0i64;
    let mut error = 0i64;
    if let Some(api) = api_conns {
        let mut all_disabled = !api.is_empty();
        for (cid, status, active) in api {
            let off = disabled(cid);
            if *active && !off {
                all_disabled = false;
            }
            if status == "active" || status == "success" {
                connected += 1;
            }
            if status == "error" || status == "expired" || status == "unavailable" {
                error += 1;
            }
        }
        if api.is_empty() {
            all_disabled = false;
        }
        return (connected, error, api.len() as i64, all_disabled);
    }
    let mut all_disabled = !p.conns.is_empty();
    for (cid, status, active) in p.conns {
        let off = disabled(cid);
        if *active && !off {
            all_disabled = false;
        }
        if *status == "active" || *status == "success" {
            connected += 1;
        }
        if *status == "error" || *status == "expired" || *status == "unavailable" {
            error += 1;
        }
    }
    if p.conns.is_empty() {
        all_disabled = false;
    }
    (connected, error, p.conns.len() as i64, all_disabled)
}

fn fetch_conn_map(setter: RwSignal<ConnMap>) {
    leptos::task::spawn_local(async move {
        if let Ok(serde_json::Value::Array(items)) = crate::api::get_json("/api/connections").await {
            setter.set(conn_map_from_api(&items));
        }
    });
}

fn use_connections_map() -> RwSignal<ConnMap> {
    let map = RwSignal::new(ConnMap::new());
    let fired = RwSignal::new(false);
    Effect::new(move |_| {
        if fired.get_untracked() {
            return;
        }
        fired.set(true);
        fetch_conn_map(map);
    });
    map
}

#[component]
#[allow(non_snake_case)]
fn MediaProviderCard(
    #[prop(into)] provider: MediaProvider,
    #[prop(into)] kind: String,
    disabled: RwSignal<Vec<String>>,
    #[prop(optional)] conn_map: Option<RwSignal<ConnMap>>,
) -> impl IntoView {
    let provider_id_for_stats = provider.id.to_string();
    let stats_sig = Signal::derive(move || {
        let map = conn_map.map(|m| m.get());
        let off = disabled.get();
        let api = map.as_ref().and_then(|m| m.get(&provider_id_for_stats));
        effective_stats(&provider, api, &move |cid: &str| off.iter().any(|d| d == cid))
    });
    let (_connected, _error, _total, all_disabled) = stats_sig.get_untracked();
    let bg = icon_bg(provider.color);
    let fb = if provider.text_icon.is_empty() {
        provider.id[..2.min(provider.id.len())].to_uppercase()
    } else {
        provider.text_icon.to_string()
    };
    let src = format!("/providers/{}.png", provider.id);
    let href = format!("/dashboard/media-providers/{}/{}", kind, provider.id);
    let pid = provider.id;
    let checked_sig = Signal::derive(move || !stats_sig.get().3);
    view! {
        <div class="group relative">
            <a href=href class="block">
                <Card pad=Pad::Xs class=format!("h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer {}", if all_disabled { "opacity-50" } else { "" })>
                    <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                        <div class="flex min-w-0 items-center gap-3">
                            <div class="size-8 rounded-lg flex items-center justify-center shrink-0" style=format!("background-color:{bg}")>
                                <ProviderIconImg src=src alt=provider.name.to_string() size=30 class="object-contain rounded-lg max-w-[30px] max-h-[30px]" fallback_text=fb fallback_color=provider.color.to_string() />
                            </div>
                            <div class="min-w-0">
                                <h3 class="font-semibold text-sm">{provider.name}</h3>
                                <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                                    {provider.no_auth.then(|| view! { <Badge variant=BadgeVariant::Success>"Ready"</Badge> })}
                                    {move || (!provider.no_auth && stats_sig.get().3).then(|| view! { <Badge variant=BadgeVariant::Default>"Disabled"</Badge> })}
                                    {move || { let s = stats_sig.get(); (!provider.no_auth && !s.3 && s.2 == 0).then(|| view! { <span class="text-xs text-text-muted">"No connections"</span> }) }}
                                    {move || { let s = stats_sig.get(); (!provider.no_auth && !s.3 && s.2 > 0 && s.0 > 0).then(|| view! { <Badge variant=BadgeVariant::Success dot=true>{format!("{} Connected", s.0)}</Badge> }) }}
                                    {move || { let s = stats_sig.get(); (!provider.no_auth && !s.3 && s.2 > 0 && s.1 > 0).then(|| view! { <Badge variant=BadgeVariant::Error dot=true>{format!("{} Error", s.1)}</Badge> }) }}
                                    {move || { let s = stats_sig.get(); (!provider.no_auth && !s.3 && s.2 > 0 && s.0 == 0 && s.1 == 0).then(|| view! { <Badge variant=BadgeVariant::Default>{format!("{} Added", s.2)}</Badge> }) }}
                                </div>
                            </div>
                        </div>
                    </div>
                </Card>
            </a>
            {move || (stats_sig.get().2 > 0).then(|| view! {
                <div class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
                    // ponytail: toggle kini PUT nyata per connection bila data dari API dengan rollback; fallback konstanta tetap lokal.
                    <ToggleBtn checked=checked_sig small=true title=if all_disabled { "Enable provider".to_string() } else { "Disable provider".to_string() } on_change=Callback::new(move |v: bool| {
                        let snapshot = disabled.get_untracked();
                        let (ids, from_api) = if let Some(map_sig) = conn_map {
                            if let Some(api) = map_sig.get().get(provider.id).cloned() {
                                (api.into_iter().map(|(cid, _, _)| cid).collect::<Vec<String>>(), true)
                            } else {
                                (provider.conns.iter().map(|(cid, _, _)| cid.to_string()).collect::<Vec<String>>(), false)
                            }
                        } else {
                            (provider.conns.iter().map(|(cid, _, _)| cid.to_string()).collect::<Vec<String>>(), false)
                        };
                        let mut next = disabled.get();
                        for cid in &ids {
                            if v {
                                next.retain(|d| d != cid);
                            } else if !next.iter().any(|d| d == cid) {
                                next.push(cid.clone());
                            }
                        }
                        disabled.set(next);
                        if from_api {
                            // ponytail: id yang sudah ter-PUT sebelum gagal tidak di-rollback satu per satu; hanya signal lokal dikembalikan.
                            if let Some(map_sig) = conn_map {
                                leptos::task::spawn_local(async move {
                                    let mut failed = false;
                                    for cid in ids {
                                        let body = serde_json::json!({ "isActive": v });
                                        if crate::api::put_json(&format!("/api/connections/{cid}"), &body).await.is_err() {
                                            failed = true;
                                            break;
                                        }
                                    }
                                    if failed {
                                        disabled.set(snapshot);
                                    } else {
                                        fetch_conn_map(map_sig);
                                    }
                                });
                            }
                        }
                        let _ = pid;
                    }) />
                </div>
            })}
        </div>
    }
}

/// Port dari `media-providers/[kind]/page.vue` (+ `web/page.vue` ringkas).
#[component]
#[allow(non_snake_case)]
pub fn MediaProvidersPage(
    #[prop(into, optional)] kind: Option<String>,
    #[prop(default = false)] web_mode: bool,
) -> impl IntoView {
    // ponytail: routing dinamis kind dibaca koordinator; tanpa prop -> "embedding" (default asal).
    let kind_id = kind.clone().unwrap_or_else(|| "embedding".to_string());
    let (show_custom, set_show_custom) = signal(false);
    let disabled = RwSignal::new(Vec::<String>::new());
    let conn_map = use_connections_map();
    let is_embedding = kind_id == "embedding";

    if web_mode {
        let web_search_providers: Vec<MediaProvider> = MEDIA_PROVIDERS
            .iter()
            .filter(|p| p.kinds.contains(&"webSearch") || p.id == "exa")
            .cloned()
            .collect();
        let web_fetch_providers: Vec<MediaProvider> = MEDIA_PROVIDERS
            .iter()
            .filter(|p| p.kinds.contains(&"webFetch") || p.id == "firecrawl")
            .cloned()
            .collect();
        let search_cards = web_search_providers
            .iter()
            .map(|p| view! { <MediaProviderCard provider=*p kind="webSearch".to_string() disabled=disabled conn_map=conn_map /> })
            .collect_view();
        let fetch_cards = web_fetch_providers
            .iter()
            .map(|p| view! { <MediaProviderCard provider=*p kind="webFetch".to_string() disabled=disabled conn_map=conn_map /> })
            .collect_view();
        let n_search = web_search_providers.len();
        let n_fetch = web_fetch_providers.len();
        return view! {
            <div class="p-8 space-y-8">
                <div class="flex flex-col gap-8">
                    <div class="mb-8">
                        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
                            <div class="flex flex-wrap items-center gap-2">
                                <span class="material-symbols-outlined text-primary">"search"</span>
                                <h2 class="text-base font-semibold">"Web Search"</h2>
                                <span class="text-xs text-text-muted">{format!("({n_search} providers · 0 combos)")}</span>
                            </div>
                            // ponytail: Create Combo asal membuat combo lewat API — disabled no-op di slice statis.
                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="add".to_string() disabled=true>"Create Combo"</Btn>
                        </div>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">{search_cards}</div>
                    </div>
                    <div class="mb-8">
                        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
                            <div class="flex flex-wrap items-center gap-2">
                                <span class="material-symbols-outlined text-primary">"language"</span>
                                <h2 class="text-base font-semibold">"Web Fetch"</h2>
                                <span class="text-xs text-text-muted">{format!("({n_fetch} providers · 0 combos)")}</span>
                            </div>
                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="add".to_string() disabled=true>"Create Combo"</Btn>
                        </div>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">{fetch_cards}</div>
                    </div>
                </div>
            </div>
        }
        .into_any();
    }

    let mut providers: Vec<&MediaProvider> = MEDIA_PROVIDERS
        .iter()
        .filter(|p| p.kinds.contains(&kind_id.as_str()))
        .collect();
    providers.sort_by_key(|p| p.priority);
    let empty = providers.is_empty();
    let kind_label = media_kind_by_id(&kind_id)
        .map(|k| k.label)
        .unwrap_or("Embedding");
    let cards = providers
        .into_iter()
        .map(|p| view! { <MediaProviderCard provider=*p kind=kind_id.clone() disabled=disabled conn_map=conn_map /> })
        .collect_view();
    view! {
        <div class="flex flex-col gap-6">
            {is_embedding.then(|| view! {
                <div class="flex items-center justify-end gap-2">
                    <Btn size=BtnSize::Sm icon="add".to_string() on_click=Callback::new(move |_| set_show_custom.set(true))>"Add Custom Embedding"</Btn>
                </div>
            })}
            {empty.then(|| view! {
                <div class="text-center py-12 border border-dashed border-border rounded-xl text-text-muted text-sm">
                    "No providers support "<strong>{kind_label}</strong>" yet."
                </div>
            })}
            {(!empty).then(|| view! {
                <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">{cards}</div>
            })}
            <Modal open=show_custom title="Add Custom Embedding".to_string() size=ModalSize::Md on_close=Callback::new(move |_| set_show_custom.set(false))>
                <CustomEmbeddingForm on_close=Callback::new(move |_| set_show_custom.set(false)) />
            </Modal>
        </div>
    }
    .into_any()
}

#[component]
#[allow(non_snake_case)]
fn CustomEmbeddingForm(#[prop(optional)] on_close: Option<Callback<()>>) -> impl IntoView {
    let (name, set_name) = signal(String::new());
    let (prefix, set_prefix) = signal(String::new());
    let (base_url, set_base_url) = signal(String::new());
    let (form_error, set_form_error) = signal(String::new());
    let saving = RwSignal::new(false);
    let close = on_close;
    let handle_save = Callback::new(move |_| {
        if saving.get_untracked() {
            return;
        }
        let name_value = name.get_untracked();
        let prefix_value = prefix.get_untracked();
        if name_value.trim().is_empty() || prefix_value.trim().is_empty() {
            return;
        }
        saving.set(true);
        set_form_error.set(String::new());
        let body = serde_json::json!({
            "type": "embedding",
            "name": name_value,
            "prefix": prefix_value,
            "baseUrl": base_url.get_untracked(),
        });
        let close_after = close;
        leptos::task::spawn_local(async move {
            let result = crate::api::post_json("/api/provider-nodes", &body).await;
            saving.set(false);
            match result {
                Ok(_) => {
                    if let Some(cb) = close_after {
                        cb.run(());
                    }
                }
                Err(crate::api::ApiError::Status(_, body_text)) => {
                    let msg = serde_json::from_str::<serde_json::Value>(&body_text)
                        .ok()
                        .and_then(|v| v.get("error").and_then(serde_json::Value::as_str).map(|s| s.to_string()))
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Tidak dapat terhubung ke server.".to_string());
                    set_form_error.set(msg);
                }
                Err(_) => set_form_error.set("Tidak dapat terhubung ke server.".to_string()),
            }
        });
    });
    view! {
        <div class="flex flex-col gap-4">
            <TextInput value=name label="Name".to_string() placeholder="Custom Embedding".to_string() on_input=Callback::new(move |v: String| set_name.set(v)) />
            <TextInput value=prefix label="Prefix".to_string() placeholder="voyage".to_string() on_input=Callback::new(move |v: String| set_prefix.set(v)) />
            <TextInput value=base_url label="Base URL".to_string() placeholder="https://api.example.com/v1".to_string() on_input=Callback::new(move |v: String| set_base_url.set(v)) />
            {move || {
                let msg = form_error.get();
                (!msg.trim().is_empty()).then(|| view! {
                    <p role="alert" class="text-xs text-red-500">{msg}</p>
                })
            }}
            <div class="flex justify-end gap-2">
                <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Btn>
                // ponytail: Save kini POST nyata ke /api/provider-nodes; mode edit tetap membuat node baru.
                <Btn disabled=move || name.get().trim().is_empty() || prefix.get().trim().is_empty() || saving.get() on_click=handle_save>"Save"</Btn>
            </div>
        </div>
    }
}

#[derive(Clone, Copy)]
struct KindExample {
    input_label: &'static str,
    input_placeholder: &'static str,
    default_input: &'static str,
    body_key: &'static str,
    default_response: &'static str,
    extra: &'static [(&'static str, &'static str, &'static str, &'static str)], // key,label,type,default
}

// ponytail: ringkasan KIND_EXAMPLE_CONFIG dari exampleShared.vue (endpoint http://localhost:3000).
fn kind_example(kind: &str) -> Option<KindExample> {
    match kind {
        "webSearch" => Some(KindExample { input_label: "Query", input_placeholder: "What is the latest news about AI?", default_input: "What is the latest news about AI?", body_key: "query", default_response: "{\n  \"results\": [\n    { \"title\": \"...\", \"url\": \"...\", \"snippet\": \"...\" }\n  ]\n}", extra: &[("search_type", "Type", "select:web,news", "web"), ("max_results", "Max results", "number", "5"), ("country", "Country", "text", ""), ("language", "Language", "text", "")] }),
        "webFetch" => Some(KindExample { input_label: "URL", input_placeholder: "https://example.com", default_input: "https://example.com", body_key: "url", default_response: "{\n  \"content\": \"...\",\n  \"title\": \"...\",\n  \"url\": \"...\"\n}", extra: &[("format", "Format", "select:markdown,text,html", "markdown"), ("max_characters", "Max chars", "number", "0")] }),
        "image" => Some(KindExample { input_label: "Prompt", input_placeholder: "A cute cat wearing a hat", default_input: "A cute cat wearing a hat", body_key: "prompt", default_response: "{\n  \"data\": [\n    { \"url\": \"...\", \"b64_json\": \"...\" }\n  ]\n}", extra: &[("n", "n", "number", "1"), ("size", "Size", "select:auto,1024x1024,1024x1536,1536x1024,1024x1792,1792x1024", "auto"), ("quality", "Quality", "select:auto,low,medium,high,standard,hd", "auto"), ("background", "Background", "select:auto,transparent,opaque", "auto"), ("response_format", "Format", "select:,url,b64_json", ""), ("output_format", "Codec", "select:png,jpeg,webp", "png")] }),
        "imageToText" => Some(KindExample { input_label: "Image URL", input_placeholder: "https://example.com/image.png", default_input: "https://upload.wikimedia.org/wikipedia/commons/thumb/3/3a/Cat03.jpg/1200px-Cat03.jpg", body_key: "url", default_response: "{\n  \"text\": \"A cat sitting on a windowsill...\",\n  \"model\": \"...\"\n}", extra: &[] }),
        "video" => Some(KindExample { input_label: "Prompt", input_placeholder: "A serene lake at sunset", default_input: "A serene lake at sunset", body_key: "prompt", default_response: "{\n  \"data\": [\n    { \"url\": \"...\" }\n  ]\n}", extra: &[] }),
        "music" => Some(KindExample { input_label: "Prompt", input_placeholder: "A calm piano melody", default_input: "A calm piano melody", body_key: "prompt", default_response: "{\n  \"data\": [\n    { \"url\": \"...\", \"format\": \"mp3\" }\n  ]\n}", extra: &[] }),
        "systemone" => Some(KindExample { input_label: "State", input_placeholder: "Situation, support ticket, or text to evaluate", default_input: "My payments have failed for three days and I am losing sales. Please help now.", body_key: "state", default_response: "{\n  \"model\": \"jev-1.13\",\n  \"answers\": {\n    \"is_urgent\": { \"type\": \"noul\", \"noul\": 0.99 }\n  },\n  \"usage\": { \"input_tokens\": 312, \"output_tokens\": 48 }\n}", extra: &[] }),
        _ => None,
    }
}

/// Generic/Embedding/TTS/STT example card ringkas setara (Run disabled, Copy lokal).
#[component]
#[allow(non_snake_case)]
fn ExampleCardGeneric(
    #[prop(into)] kind: String,
    #[prop(into)] provider_id: String,
    #[prop(default = String::new(), into)] custom_alias: String,
) -> impl IntoView {
    let cfg = kind_example(&kind);
    let endpoint_base = "http://localhost:3000";
    let copied = RwSignal::new(None::<String>);
    let is_embedding = kind == "embedding";
    let is_tts = kind == "tts";
    let is_stt = kind == "stt";
    if is_embedding || is_tts || is_stt {
        let (model, set_model) = signal(match kind.as_str() {
            "tts" => "tts-1".to_string(),
            "stt" => "whisper-1".to_string(),
            _ => "text-embedding-3-small".to_string(),
        });
        let (input, set_input) = signal(match kind.as_str() {
            "tts" => "Hello from 9Router".to_string(),
            "stt" => "https://example.com/audio.mp3".to_string(),
            _ => "Hello, world!".to_string(),
        });
        let (api_key_v, set_api_key_v) = signal(String::new());
        let kind_path = kind_example_path(&kind).to_string();
        let curl_fn = {
            let kind_path = kind_path.clone();
            move || {
                let key_v = api_key_v.get();
                let key_s = if key_v.is_empty() {
                    "sk-...".to_string()
                } else {
                    key_v
                };
                format!("curl {endpoint_base}{} \\\n  -H \"Authorization: Bearer {}\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{{\"model\":\"{}\",\"input\":\"{}\"}}'", kind_path, key_s, model.get(), input.get())
            }
        };
        let curl_fn2 = {
            let kind_path = kind_path.clone();
            move || {
                let key_v = api_key_v.get();
                let key_s = if key_v.is_empty() {
                    "sk-...".to_string()
                } else {
                    key_v
                };
                format!("curl {endpoint_base}{} \\\n  -H \"Authorization: Bearer {}\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{{\"model\":\"{}\",\"input\":\"{}\"}}'", kind_path, key_s, model.get(), input.get())
            }
        };
        return view! {
            <Card>
                <h2 class="text-lg font-semibold mb-4">"Example"</h2>
                <div class="flex flex-col gap-2.5">
                    <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"Model"</span>
                        <div class="w-full min-w-0 flex-1">
                            <input type="text" prop:value=move || model.get() on:input=move |ev| set_model.set(event_target_value(&ev)) class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono" />
                        </div>
                    </label>
                    <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"Endpoint"</span>
                        <div class="w-full min-w-0 flex-1"><span class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate block">{format!("{}{}", endpoint_base, kind_example_path(&kind))}</span></div>
                    </label>
                    <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"API Key"</span>
                        <div class="w-full min-w-0 flex-1">
                            <input type="password" placeholder="sk-..." prop:value=move || api_key_v.get() on:input=move |ev| set_api_key_v.set(event_target_value(&ev)) class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono" />
                        </div>
                    </label>
                    <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">{if is_stt { "Audio URL" } else if is_tts { "Text" } else { "Input" }}</span>
                        <div class="w-full min-w-0 flex-1">
                            <div class="relative">
                                <input prop:value=move || input.get() on:input=move |ev| set_input.set(event_target_value(&ev)) class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary" />
                                <button type="button" class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors" on:click=move |_| set_input.set(String::new())>
                                    <span class="material-symbols-outlined text-[14px]">"close"</span>
                                </button>
                            </div>
                        </div>
                    </label>
                    {is_embedding.then(|| view! {
                        <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                            <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"Dimensions"</span>
                            <div class="w-full min-w-0 flex-1"><input type="number" min="1" placeholder="optional, e.g. 512, 1024 (leave empty for default)" class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary" /></div>
                        </label>
                    })}
                    <div class="flex items-center justify-end gap-2 pt-2">
                        // ponytail: Run asal memanggil API media — disabled/no-op di slice statis, tanpa respons palsu.
                        <Btn disabled=true icon="play_arrow".to_string()>"Run"</Btn>
                        <Btn variant=BtnVariant::Secondary icon="content_copy".to_string() on_click=Callback::new(move |_| copy_local(&curl_fn(), copied, "curl"))>{move || if copied.get().as_deref() == Some("curl") { "Copied" } else { "Copy cURL" }}</Btn>
                    </div>
                    <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre">{move || curl_fn2()}</pre>
                    <span class="sr-only">{move || copied.get().clone().unwrap_or_default()}</span>
                </div>
            </Card>
        }
        .into_any();
    }
    let Some(cfg) = cfg else {
        return view! { <span></span> }.into_any();
    };
    let (input_sig, set_input_sig) = signal(cfg.default_input.to_string());
    let alias = if custom_alias.is_empty() {
        provider_id.clone()
    } else {
        custom_alias.clone()
    };
    let (model_sig, set_model_sig) = signal(format!("{}/{}", alias, cfg.body_key));
    let endpoint = format!("{}{}", endpoint_base, kind_example_path(&kind));
    let endpoint_curl = endpoint.clone();
    let body_key = cfg.body_key;
    let curl_fn = {
        let endpoint_curl = endpoint_curl.clone();
        move || {
            format!("curl {} \\\n  -H \"Content-Type: application/json\" \\\n  -d '{{\"{}\":\"{}\",\"model\":\"{}\"}}'", endpoint_curl, body_key, input_sig.get(), model_sig.get())
        }
    };
    let curl_fn2 = {
        let endpoint_curl = endpoint_curl.clone();
        move || {
            format!("curl {} \\\n  -H \"Content-Type: application/json\" \\\n  -d '{{\"{}\":\"{}\",\"model\":\"{}\"}}'", endpoint_curl, body_key, input_sig.get(), model_sig.get())
        }
    };
    view! {
        <Card>
            <h2 class="text-lg font-semibold mb-4">"Example"</h2>
            <div class="flex flex-col gap-2.5">
                <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                    <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"Model"</span>
                    <div class="w-full min-w-0 flex-1">
                        <input type="text" prop:value=move || model_sig.get() on:input=move |ev| set_model_sig.set(event_target_value(&ev)) placeholder="provider/model-id" class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono" />
                    </div>
                </label>
                <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                    <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"Endpoint"</span>
                    <div class="w-full min-w-0 flex-1"><span class="px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate block">{endpoint.clone()}</span></div>
                </label>
                <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                    <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">"API Key"</span>
                    <div class="w-full min-w-0 flex-1"><span class="px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate block"><span class="text-text-muted italic">"No key configured"</span></span></div>
                </label>
                <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                    <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">{cfg.input_label}</span>
                    <div class="w-full min-w-0 flex-1">
                        <div class="relative">
                            <input placeholder=cfg.input_placeholder prop:value=move || input_sig.get() on:input=move |ev| set_input_sig.set(event_target_value(&ev)) class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary" />
                            <button type="button" class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors" on:click=move |_| set_input_sig.set(String::new())>
                                <span class="material-symbols-outlined text-[14px]">"close"</span>
                            </button>
                        </div>
                    </div>
                </label>
                {cfg.extra.iter().map(|(key, label, typ, def)| {
                    let opts: Vec<&str> = typ.strip_prefix("select:").map(|s| s.split(',').collect()).unwrap_or_default();
                    view! {
                        <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
                            <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">{*label}</span>
                            <div class="w-full min-w-0 flex-1">
                                {if !opts.is_empty() {
                                    view! {
                                        <select class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary">
                                            {opts.iter().map(|o| view! { <option value=*o selected=*o == *def>{*o}</option> }).collect_view()}
                                        </select>
                                    }
                                    .into_any()
                                } else {
                                    view! { <input type=if *typ == "number" { "number" } else { "text" } placeholder=*def class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary" /> }.into_any()
                                }}
                                <span class="sr-only">{*key}</span>
                            </div>
                        </label>
                    }
                }).collect_view()}
                <div class="flex items-center justify-end gap-2 pt-2">
                    // ponytail: Run asal memanggil API media — disabled/no-op di slice statis, tanpa respons palsu.
                    <Btn disabled=true icon="play_arrow".to_string()>"Run"</Btn>
                    <Btn variant=BtnVariant::Secondary icon="content_copy".to_string() on_click=Callback::new(move |_| copy_local(&curl_fn(), copied, "curl"))>{move || if copied.get().as_deref() == Some("curl") { "Copied" } else { "Copy cURL" }}</Btn>
                </div>
                <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre">{move || curl_fn2()}</pre>
                <p class="text-[11px] text-text-muted">"Expected response (preview):"</p>
                <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre">{cfg.default_response}</pre>
                <span class="sr-only">{move || copied.get().clone().unwrap_or_default()}</span>
            </div>
        </Card>
    }
    .into_any()
}

fn kind_example_path(kind: &str) -> &'static str {
    match kind {
        "embedding" => "/v1/embeddings",
        "tts" => "/v1/audio/speech",
        "stt" => "/v1/audio/transcriptions",
        "webSearch" => "/v1/search",
        "webFetch" => "/v1/web/fetch",
        "image" => "/v1/images/generations",
        "imageToText" => "/v1/images/understanding",
        "video" => "/v1/videos/generations",
        "music" => "/v1/audio/music",
        "systemone" => "/v1/systemone",
        _ => "/v1/embeddings",
    }
}

/// Port dari `media-providers/[kind]/[id]/page.vue`.
#[component]
#[allow(non_snake_case)]
pub fn MediaProviderDetailPage(
    #[prop(into, optional)] kind: Option<String>,
    #[prop(into, optional)] id: Option<String>,
) -> impl IntoView {
    // ponytail: routing dinamis kind/id dibaca koordinator; tanpa prop -> fallback provider pertama yang cocok dengan kind (pola asal preview).
    let route_kind = kind.clone().unwrap_or_else(|| "embedding".to_string());
    let route_id = id.clone().unwrap_or_else(|| "openrouter".to_string());
    let is_custom = route_id.starts_with("custom-embedding-") && route_kind == "embedding";
    let provider = if is_custom {
        None
    } else {
        media_provider_by_id(&route_id).or_else(|| {
            MEDIA_PROVIDERS
                .iter()
                .find(|p| p.kinds.contains(&route_kind.as_str()))
        })
    };
    let kind_cfg = media_kind_by_id(&route_kind).unwrap_or(&MEDIA_KINDS[0]);
    let (show_edit, set_show_edit) = signal(false);
    let (proxy_pool, set_proxy_pool) = signal("__none__".to_string());
    let (rotate, set_rotate) = signal("none".to_string());
    let detail_conn_map = use_connections_map();

    let (p_name, p_color, p_text, p_id_str, _p_alias) = if is_custom {
        (
            "Custom Embedding".to_string(),
            "#6366F1".to_string(),
            "CE".to_string(),
            route_id.clone(),
            "voyage".to_string(),
        )
    } else if let Some(p) = provider {
        (
            p.name.to_string(),
            p.color.to_string(),
            p.text_icon.to_string(),
            p.id.to_string(),
            p.alias.to_string(),
        )
    } else {
        (
            "OpenRouter".to_string(),
            "#F97316".to_string(),
            "OR".to_string(),
            "openrouter".to_string(),
            "openrouter".to_string(),
        )
    };
    let kinds_list: Vec<&'static str> = if is_custom {
        vec!["embedding"]
    } else if let Some(p) = provider {
        p.kinds.to_vec()
    } else {
        vec!["llm", "embedding"]
    };
    let route_kind_v = route_kind.clone();
    let p_id_for_detail = p_id_str.clone();
    let kinds_badges = kinds_list
        .iter()
        .map(|k| {
            let kv = *k;
            let variant = if kv == route_kind_v.as_str() {
                BadgeVariant::Primary
            } else {
                BadgeVariant::Default
            };
            view! { <Badge variant=variant>{kv.to_uppercase()}</Badge> }.into_any()
        })
        .collect_view();
    let p_id_oauth = p_id_str.clone();
    let kind_notice = if !is_custom && route_kind == "image" {
        provider.map(|p| p.kind_notice_image).unwrap_or("")
    } else {
        ""
    };
    let provider_notice = if !is_custom {
        provider.map(|p| p.notice_text).unwrap_or("")
    } else {
        ""
    };
    let api_key_url = provider.map(|p| p.api_key_url).unwrap_or("");
    let is_oauth_shared = route_kind == "stt" && (route_id == "codex" || route_id == "gemini");
    let show_example = !is_custom
        && (kind_example(&route_kind).is_some()
            || route_kind == "embedding"
            || route_kind == "tts"
            || route_kind == "stt");

    view! {
        <div class="flex flex-col gap-8">
            <div>
                <a href=format!("/dashboard/media-providers/{route_kind}") class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4">
                    <span class="material-symbols-outlined text-lg">"arrow_back"</span>{kind_cfg.label}
                </a>
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:gap-4">
                    <div class="size-12 rounded-lg flex items-center justify-center shrink-0" style=format!("background-color:{}15", p_color)>
                        <ProviderIconImg src=format!("/providers/{p_id_str}.png") alt=p_name.clone() size=48 class="object-contain rounded-lg max-w-[48px] max-h-[48px]" fallback_text=p_text.clone() fallback_color=p_color.clone() />
                    </div>
                    <div class="flex-1">
                        <div class="flex flex-wrap items-center gap-2 sm:gap-3">
                            <h1 class="text-3xl font-semibold tracking-tight">{p_name.clone()}</h1>
                            {(!is_custom && !api_key_url.is_empty()).then(|| view! {
                                <a href=api_key_url target="_blank" rel="noopener noreferrer" class="text-xs text-primary hover:underline inline-flex items-center gap-1">
                                    <span class="material-symbols-outlined text-sm">"open_in_new"</span>"Get API Key"
                                </a>
                            })}
                        </div>
                        <div class="flex items-center gap-1.5 mt-1 flex-wrap">
                            {is_custom.then(|| view! { <Badge variant=BadgeVariant::Default>"Custom · voyage"</Badge> })}
                            {kinds_badges}
                        </div>
                    </div>
                    {is_custom.then(|| view! {
                        <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="edit".to_string() on_click=Callback::new(move |_| set_show_edit.set(true))>"Edit"</Btn>
                            // ponytail: tombol Delete asal memanggil API provider-nodes -> disabled no-op pada static preview.
                            <Btn size=BtnSize::Sm variant=BtnVariant::Secondary icon="delete".to_string() disabled=true>"Delete"</Btn>
                        </div>
                    })}
                </div>
            </div>

            {(!kind_notice.is_empty()).then(|| view! {
                <div class="flex items-start gap-3 px-4 py-3 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-600 dark:text-amber-400">
                    <span class="material-symbols-outlined text-[20px] mt-0.5">"warning"</span>
                    <p class="text-sm">{kind_notice}</p>
                </div>
            })}
            {(!provider_notice.is_empty()).then(|| view! {
                <div class="flex flex-col gap-2 rounded-lg border border-blue-500/30 bg-blue-500/10 px-3 py-2 sm:flex-row sm:items-center">
                    <span class="material-symbols-outlined text-[16px] text-blue-500 shrink-0">"info"</span>
                    <p class="min-w-0 flex-1 text-xs leading-relaxed text-blue-600 dark:text-blue-400">{provider_notice}</p>
                    {(!api_key_url.is_empty()).then(|| view! {
                        <a href=api_key_url target="_blank" rel="noopener noreferrer" class="inline-flex justify-center rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white transition-colors hover:bg-blue-700 sm:py-0.5">"Get API Key →"</a>
                    })}
                </div>
            })}

            {provider.map(|p| p.no_auth).unwrap_or(false).then(|| view! {
                <Card>
                    <h2 class="text-lg font-semibold mb-3">{format!("{} Config", kind_cfg.label)}</h2>
                    <div class="flex flex-col gap-3">
                        <label class="flex flex-col gap-1.5"><span class="text-sm font-medium">"Proxy Pool"</span>
                            <select prop:value=move || proxy_pool.get() on:change=move |ev| set_proxy_pool.set(event_target_value(&ev)) class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary">
                                <option value="__none__">"None"</option><option value="pool-1">"Default Pool"</option><option value="pool-2">"EU Pool"</option>
                            </select>
                        </label>
                        <label class="flex flex-col gap-1.5"><span class="text-sm font-medium">"Rotate Strategy"</span>
                            <select prop:value=move || rotate.get() on:change=move |ev| set_rotate.set(event_target_value(&ev)) class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary">
                                <option value="none">"None"</option><option value="round_robin">"Round Robin"</option><option value="sticky">"Sticky"</option>
                            </select>
                        </label>
                        <p class="text-xs text-text-muted">"Static preview: proxy settings are local state only."</p>
                    </div>
                </Card>
            })}
            {is_oauth_shared.then(|| view! {
                <Card>
                    <p class="text-sm text-text-muted mb-3">"This service shares your existing OAuth connections."</p>
                    <a href=format!("/dashboard/providers/{p_id_oauth}") class="text-primary hover:underline">"Manage OAuth connections →"</a>
                </Card>
            })}
            {(!provider.map(|p| p.no_auth).unwrap_or(false) && !is_oauth_shared).then(|| view! {
                <Card>
                    <h2 class="text-lg font-semibold mb-3">"Connections"</h2>
                    {move || {
                        let detail_map = detail_conn_map.get();
                        let api = detail_map.get(&p_id_for_detail);
                        match api {
                            Some(api) if !api.is_empty() => view! {
                                <div class="flex flex-col gap-2 text-sm">
                                    {api.iter().map(|(cid, status, active)| view! {
                                        <div class="flex items-center justify-between gap-3">
                                            <span class="min-w-0 truncate">{cid.clone()}</span>
                                            <span class="shrink-0 text-xs text-text-muted">{format!("{} · {}", status, if *active { "active" } else { "inactive" })}</span>
                                        </div>
                                    }).collect_view()}
                                </div>
                            }.into_any(),
                            _ => view! {
                                <p class="text-sm text-text-muted">"No connections yet in static preview. Manage connections from the Providers page."</p>
                            }.into_any(),
                        }
                    }}
                    <div class="mt-3">
                        <a href="/dashboard/providers" class="text-primary hover:underline text-sm">"Open Providers →"</a>
                    </div>
                </Card>
            })}

            {(route_kind != "tts" && route_kind != "webSearch" && route_kind != "webFetch").then(|| view! {
                <Card>
                    <h2 class="text-lg font-semibold mb-3">"Models"</h2>
                    <p class="text-sm text-text-muted">"Model catalog is loaded from the Providers area in the live app; static preview shows no fake models."</p>
                </Card>
            })}

            {(!is_custom).then(|| view! {
                <Card>
                    <h2 class="text-lg font-semibold mb-3">{format!("{} Config", kind_cfg.label)}</h2>
                    <div class="grid gap-2 text-sm">
                        <div class="flex justify-between"><span class="text-text-muted">"Mode"</span><code class="font-mono text-xs">"chat-completions"</code></div>
                        <div class="flex justify-between"><span class="text-text-muted">"Default model"</span><code class="font-mono text-xs">"claude-3-opus"</code></div>
                        <div class="flex justify-between"><span class="text-text-muted">"Free tier"</span><span>"available"</span></div>
                    </div>
                </Card>
            })}

            <Modal open=show_edit title="Edit Custom Embedding".to_string() on_close=Callback::new(move |_| set_show_edit.set(false))>
                <CustomEmbeddingForm on_close=Callback::new(move |_| set_show_edit.set(false)) />
            </Modal>

            {show_example.then(|| view! { <ExampleCardGeneric kind=route_kind.clone() provider_id=p_id_str.clone() custom_alias=if is_custom { "voyage".to_string() } else { String::new() } /> })}
            <span class="sr-only">{move || provider_icon_src("")}</span>
        </div>
    }
}

/// Port dari `media-providers/combo/[id]/page.vue` ringkas (dipakai MediaProvidersPage web_mode=false bila kind=combo).
#[component]
#[allow(non_snake_case)]
pub fn MediaComboPage() -> impl IntoView {
    let (name, set_name) = signal("My Combo".to_string());
    let (round_robin, set_round_robin) = signal(false);
    view! {
        <div class="flex flex-col gap-6">
            <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
                <div class="flex items-center gap-3 min-w-0">
                    <a href="/dashboard/media-providers/web" class="text-text-muted hover:text-primary"><span class="material-symbols-outlined">"arrow_back"</span>"Web Providers"</a>
                    <div class="size-10 rounded-lg bg-brand-500/10 flex items-center justify-center"><span class="material-symbols-outlined text-primary">"layers"</span></div>
                    <div class="min-w-0">
                        <p class="text-xs text-text-muted">"Web Fetch Combo"</p>
                        <code class="text-lg font-semibold font-mono">{move || name.get()}</code>
                    </div>
                </div>
                // ponytail: Delete combo asal memanggil API — disabled/no-op di slice statis.
                <Btn variant=BtnVariant::Outline icon="delete".to_string() disabled=true>"Delete"</Btn>
            </div>
            <Card>
                <h2 class="text-lg font-semibold mb-3">"Settings"</h2>
                <div class="flex flex-col gap-4">
                    <div>
                        <TextInput value=name label="Combo Name".to_string() on_input=Callback::new(move |v: String| set_name.set(v)) />
                        <p class="text-[10px] text-text-muted mt-0.5">"Only letters, numbers, -, _ and ."</p>
                    </div>
                    <div class="flex items-center justify-between">
                        <div>
                            <p class="text-sm font-medium">"Round Robin"</p>
                            <p class="text-xs text-text-muted">"Rotate providers across requests instead of strict fallback order."</p>
                        </div>
                        // ponytail: toggle asal menyimpan lewat API — state lokal saja.
                        <ToggleBtn checked=round_robin on_change=Callback::new(move |v: bool| set_round_robin.set(v)) />
                    </div>
                </div>
            </Card>
            <Card>
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
                    <div>
                        <h2 class="text-lg font-semibold">"Providers"</h2>
                        <p class="text-xs text-text-muted">"Tried in order (top-down) or rotated when round-robin is on."</p>
                    </div>
                    // ponytail: Add Provider asal membuka picker API — disabled/no-op di slice statis.
                    <Btn size=BtnSize::Sm icon="add".to_string() disabled=true>"Add Provider"</Btn>
                </div>
                <div class="text-center py-6 border border-dashed border-border rounded-xl text-text-muted text-sm">"No providers yet."</div>
            </Card>
        </div>
    }
}
