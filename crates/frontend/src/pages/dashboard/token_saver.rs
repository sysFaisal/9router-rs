//! Port statis 1:1 dari `token-saver/page.vue` + `token-saver/TokenSaverClient.vue`.
//!
//! ponytail: settings kini dari GET+PUT nyata; status proses headroom/pxpipe tetap preview
//! (fetch/polling status/health/log diganti konstanta `preview*`), aksi API proses
//! (start/stop/install/remove/recheck) tetap disabled/no-op,
//! tanpa toast sukses palsu. Blok PXPIPE tersembunyi asal (`v-if="false"`) dan
//! modal PXPIPE asal selalu tertutup (`:is-open="false"`) dipertahankan sebagai
//! tidak dirender/tertutup. Copy memakai clipboard lokal (bukan jaringan).

use leptos::prelude::*;

use super::tools::copy_local;
use super::{Btn, BtnSize, BtnVariant, Card, Modal, Pad, TextInput, ToggleBtn};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_SETTINGS: TokenSaverSettings = TokenSaverSettings {
    rtk_enabled: true,
    headroom_enabled: false,
    headroom_url: "http://localhost:8787",
    headroom_timeout_ms: 3000,
    headroom_code_aware: false,
    headroom_kompress: true,
    caveman_enabled: false,
    caveman_level: "full",
    ponytail_enabled: false,
    ponytail_level: "full",
    custom_prompt_enabled: false,
    custom_prompt: "",
    rea_allow_enabled: false,
    pxpipe_enabled: false,
    pxpipe_min_chars: 25000,
};

#[derive(Clone, Copy)]
struct TokenSaverSettings {
    rtk_enabled: bool,
    headroom_enabled: bool,
    headroom_url: &'static str,
    headroom_timeout_ms: i64,
    headroom_code_aware: bool,
    headroom_kompress: bool,
    caveman_enabled: bool,
    caveman_level: &'static str,
    ponytail_enabled: bool,
    ponytail_level: &'static str,
    custom_prompt_enabled: bool,
    custom_prompt: &'static str,
    rea_allow_enabled: bool,
    pxpipe_enabled: bool,
    pxpipe_min_chars: i64,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_CAVEMAN_LEVELS: &[(&str, &str, &str)] = &[
    ("lite", "Lite", "Drop filler, keep grammar"),
    ("full", "Full", "Drop articles, fragments OK"),
    ("ultra", "Ultra", "Telegraphic, max compression"),
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_PONYTAIL_LEVELS: &[(&str, &str, &str)] = &[
    ("lite", "Lite", "Build asked, name lazier option"),
    ("full", "Full", "Ladder enforced: stdlib/native first"),
    ("ultra", "Ultra", "YAGNI extremist, deletion first"),
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_HEADROOM_STATUS: (&str, bool, bool, bool, bool, Option<&str>) = ("Not installed", false, false, true, false, None);
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const PREVIEW_PXPIPE_STATUS: (&str, bool, bool) = ("Not installed", false, false);

fn bool_field(v: &serde_json::Value, key: &str, fallback: bool) -> bool {
    v.get(key).and_then(serde_json::Value::as_bool).unwrap_or(fallback)
}

fn str_field(v: &serde_json::Value, key: &str, fallback: &str) -> String {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => fallback.to_string(),
    }
}

fn put_revert(
    field: &'static str,
    value: serde_json::Value,
    revert: impl FnOnce() + Send + 'static,
) {
    leptos::task::spawn_local(async move {
        let body = serde_json::json!({ field: value });
        if crate::api::put_json("/api/settings", &body).await.is_err() {
            revert();
        }
    });
}

fn level_buttons(
    levels: &'static [(&'static str, &'static str, &'static str)],
    current: RwSignal<String>,
    set: RwSignal<String>,
    field: &'static str,
    enabled: RwSignal<bool>,
) -> impl IntoView {
    let desc = move || {
        current.with(|c| levels.iter().find(|(id, _, _)| *id == c.as_str()).map(|(_, _, d)| *d).unwrap_or(""))
    };
    view! {
        <div class="flex flex-col items-end gap-1">
            <div class="flex items-center gap-1.5">
                {levels.iter().map(|(id, label, desc_txt)| {
                    let id_owned = id.to_string();
                    let desc_owned = desc_txt.to_string();
                    let id_for_class = id_owned.clone();
                    view! {
                        <button
                            type="button"
                            aria-pressed={let io = id_owned.clone(); move || current.get() == io}
                            title=desc_owned.clone()
                            class=move || {
                                format!(
                                    "px-3 py-1.5 rounded-full text-xs font-medium border transition-colors {}",
                                    if current.get() == id_for_class.clone() {
                                        "bg-primary/10 text-primary border-primary/40"
                                    } else {
                                        "bg-transparent border-border text-text-muted hover:bg-surface-2"
                                    }
                                )
                            }
                            on:click={
                                let id2 = id.to_string();
                                move |_| {
                                    let prev = set.get_untracked();
                                    set.set(id2.clone());
                                    if enabled.get_untracked() {
                                        let chosen = id2.clone();
                                        let set2 = set;
                                        put_revert(field, serde_json::Value::String(chosen), move || set2.set(prev));
                                    }
                                }
                            }
                        >
                            {label.to_string()}
                        </button>
                    }
                }).collect_view()}
            </div>
            <p class="text-xs text-primary">{desc}</p>
        </div>
    }
}

#[component]
pub fn TokenSaverPage() -> impl IntoView {
    let s = PREVIEW_SETTINGS;
    let (rtk_enabled, set_rtk_enabled) = signal(s.rtk_enabled);
    let (headroom_enabled, set_headroom_enabled) = signal(s.headroom_enabled);
    let (headroom_url, set_headroom_url) = signal(s.headroom_url.to_string());
    let (headroom_timeout, _set_headroom_timeout) = signal(s.headroom_timeout_ms.to_string());
    let (code_aware, set_code_aware) = signal(s.headroom_code_aware);
    let (kompress, _set_kompress) = signal(s.headroom_kompress);
    let caveman_enabled = RwSignal::new(s.caveman_enabled);
    let caveman_level = RwSignal::new(s.caveman_level.to_string());
    let ponytail_enabled = RwSignal::new(s.ponytail_enabled);
    let ponytail_level = RwSignal::new(s.ponytail_level.to_string());
    let (custom_enabled, set_custom_enabled) = signal(s.custom_prompt_enabled);
    let (custom_prompt, set_custom_prompt) = signal(s.custom_prompt.to_string());
    let (rea_enabled, set_rea_enabled) = signal(s.rea_allow_enabled);
    let (pxpipe_enabled, set_pxpipe_enabled) = signal(s.pxpipe_enabled);
    let (pxpipe_min_chars, set_pxpipe_min_chars) = signal(s.pxpipe_min_chars.to_string());

    let settings_loaded = RwSignal::new(false);
    Effect::new(move |_| {
        if settings_loaded.get_untracked() {
            return;
        }
        settings_loaded.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/settings").await {
                if v.is_object() {
                    set_rtk_enabled.set(bool_field(&v, "rtkEnabled", s.rtk_enabled));
                    set_headroom_enabled.set(bool_field(&v, "headroomEnabled", s.headroom_enabled));
                    set_headroom_url.set(str_field(&v, "headroomUrl", s.headroom_url));
                    _set_headroom_timeout.set(str_field(&v, "headroomTimeoutMs", &s.headroom_timeout_ms.to_string()));
                    set_code_aware.set(bool_field(&v, "headroomCompressUserMessages", s.headroom_code_aware));
                    // ponytail: kompress tidak punya field settings yang terbaca; tetap preview lokal.
                    caveman_enabled.set(bool_field(&v, "cavemanEnabled", s.caveman_enabled));
                    caveman_level.set(str_field(&v, "cavemanLevel", s.caveman_level));
                    ponytail_enabled.set(bool_field(&v, "ponytailEnabled", s.ponytail_enabled));
                    ponytail_level.set(str_field(&v, "ponytailLevel", s.ponytail_level));
                    set_custom_enabled.set(bool_field(&v, "customPromptEnabled", s.custom_prompt_enabled));
                    set_custom_prompt.set(str_field(&v, "customPrompt", s.custom_prompt));
                    set_rea_enabled.set(bool_field(&v, "reaAllowEnabled", s.rea_allow_enabled));
                    set_pxpipe_enabled.set(bool_field(&v, "pxpipeEnabled", s.pxpipe_enabled));
                    set_pxpipe_min_chars.set(str_field(&v, "pxpipeMinChars", &s.pxpipe_min_chars.to_string()));
                }
            }
        });
    });

    let (show_headroom_modal, set_show_headroom_modal) = signal(false);
    // ponytail: modal PXPIPE asal selalu tertutup (:is-open="false") — dipertahankan tertutup; aksi di dalamnya no-op tanpa fetch.
    let show_pxpipe_modal = false;
    let copied = RwSignal::new(None::<String>);
    // ponytail: headroom status preview: installed=false, running=false.
    let (headroom_status_label, _hr_installed, _hr_running, _hr_local_url, _hr_python, _hr_pid) = PREVIEW_HEADROOM_STATUS;
    let (pxpipe_status_label, _px_installed, _px_running) = PREVIEW_PXPIPE_STATUS;
    let pip_cmd = "pip install \"headroom-ai[proxy]\"";

    // ponytail: aksi API headroom/pxpipe (start/stop/install/recheck) dibuat disabled/no-op lokal.
    let noop = Callback::<()>::new(move |_| {});

    view! {
        <div class="space-y-6 p-6">
            <Card pad=Pad::Md>
                <div class="flex items-center justify-between mb-2">
                    <h2 class="text-lg font-semibold flex items-center gap-2">
                        <span class="material-symbols-outlined text-primary">"bolt"</span>
                        "Token Saver"
                    </h2>
                </div>

                <div class="flex items-center justify-between pt-2 pb-4 border-b border-border gap-4">
                    <div class="min-w-0 flex-1">
                        <p class="font-medium">
                            "Compress tool output "
                            <a href="https://github.com/rtk-ai/rtk" target="_blank" rel="noreferrer" class="text-xs font-normal text-primary underline hover:opacity-80">"(RTK)"</a>
                        </p>
                        <p class="text-sm text-text-muted">"git/grep/ls/tree/logs → 60-90% fewer input tokens"</p>
                    </div>
                    <ToggleBtn checked=rtk_enabled on_change=Callback::new(move |v: bool| {
                        let prev = rtk_enabled.get_untracked();
                        set_rtk_enabled.set(v);
                        put_revert("rtkEnabled", serde_json::Value::Bool(v), move || set_rtk_enabled.set(prev));
                    }) />
                </div>

                <div class="flex items-center justify-between py-4 gap-4 flex-wrap">
                    <div class="min-w-0 flex-1">
                        <div class="flex items-center gap-3 flex-wrap">
                            <p class="font-medium">
                                "Compress context "
                                <a href="https://github.com/chopratejas/headroom" target="_blank" rel="noreferrer" class="text-xs font-normal text-primary underline hover:opacity-80">"(Headroom)"</a>
                            </p>
                            <span class="text-xs px-2 py-0.5 rounded bg-warning/15 text-warning">{headroom_status_label}</span>
                            <button type="button" class="text-xs text-primary underline hover:opacity-80" on:click=move |_| set_show_headroom_modal.set(true)>"Setup"</button>
                        </div>
                        <p class="text-sm text-text-muted mt-1">"Compress prompts via /v1/compress before routing to the model"</p>
                    </div>
                    <ToggleBtn checked=headroom_enabled on_change=Callback::new(move |v: bool| {
                        let prev = headroom_enabled.get_untracked();
                        let prev_url = headroom_url.get_untracked();
                        set_headroom_url.update(|u| if u.trim().is_empty() { *u = "http://localhost:8787".to_string(); });
                        set_headroom_enabled.set(v);
                        put_revert("headroomEnabled", serde_json::Value::Bool(v), move || {
                            set_headroom_enabled.set(prev);
                            set_headroom_url.set(prev_url);
                        });
                    }) />
                </div>

                <div class="flex items-center justify-between pt-4 border-t border-border gap-4 flex-wrap">
                    <div class="min-w-0 flex-1">
                        <p class="font-medium">
                            "Compress LLM output "
                            <a href="https://github.com/JuliusBrussee/caveman" target="_blank" rel="noreferrer" class="text-xs font-normal text-primary underline hover:opacity-80">"(Caveman)"</a>
                        </p>
                        <p class="text-sm text-text-muted">"Terse-style system prompt → ~65% fewer output tokens (up to 87%)"</p>
                    </div>
                    <div class="flex items-center gap-3 shrink-0">
                        {move || if caveman_enabled.get() {
                            let v = level_buttons(PREVIEW_CAVEMAN_LEVELS, caveman_level, caveman_level, "cavemanLevel", caveman_enabled);
                            Some(v.into_any())
                        } else { None }}
                        <ToggleBtn checked=caveman_enabled on_change=Callback::new(move |v: bool| {
                            let prev = caveman_enabled.get_untracked();
                            caveman_enabled.set(v);
                            put_revert("cavemanEnabled", serde_json::Value::Bool(v), move || caveman_enabled.set(prev));
                        }) />
                    </div>
                </div>

                <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
                    <div class="min-w-0 flex-1">
                        <p class="font-medium">
                            "Lazy senior dev "
                            <a href="https://github.com/DietrichGebert/ponytail" target="_blank" rel="noreferrer" class="text-xs font-normal text-primary underline hover:opacity-80">"(Ponytail)"</a>
                        </p>
                        <p class="text-sm text-text-muted">"Bias the model toward minimal code: YAGNI, reuse stdlib, deletion over addition"</p>
                    </div>
                    <div class="flex items-center gap-3 shrink-0">
                        {move || if ponytail_enabled.get() {
                            let v = level_buttons(PREVIEW_PONYTAIL_LEVELS, ponytail_level, ponytail_level, "ponytailLevel", ponytail_enabled);
                            Some(v.into_any())
                        } else { None }}
                        <ToggleBtn checked=ponytail_enabled on_change=Callback::new(move |v: bool| {
                            let prev = ponytail_enabled.get_untracked();
                            ponytail_enabled.set(v);
                            put_revert("ponytailEnabled", serde_json::Value::Bool(v), move || ponytail_enabled.set(prev));
                        }) />
                    </div>
                </div>

                <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
                    <div class="min-w-0 flex-1">
                        <p class="font-medium">"Custom system prompt"</p>
                        <p class="text-sm text-text-muted">"Appends your own instruction to every request, independently of the savers above"</p>
                    </div>
                    <ToggleBtn checked=custom_enabled on_change=Callback::new(move |v: bool| {
                        let prev = custom_enabled.get_untracked();
                        set_custom_enabled.set(v);
                        // ponytail: teks textarea saja tetap lokal; customPrompt ikut PUT saat toggle berubah.
                        let prompt = custom_prompt.get_untracked();
                        leptos::task::spawn_local(async move {
                            let body = serde_json::json!({ "customPromptEnabled": v, "customPrompt": prompt });
                            if crate::api::put_json("/api/settings", &body).await.is_err() {
                                set_custom_enabled.set(prev);
                            }
                        });
                    }) />
                </div>
                {move || if custom_enabled.get() {
                    Some(view! {
                        <div class="pt-3">
                            <textarea
                                id="custom-prompt"
                                aria-label="Custom system prompt"
                                rows="4"
                                placeholder="e.g. Prefer editing existing files over creating new ones."
                                class="w-full rounded border border-border bg-transparent p-2 text-xs"
                                prop:value=move || custom_prompt.get()
                                on:input=move |ev| set_custom_prompt.set(event_target_value(&ev))
                            />
                            <p class="text-xs text-text-muted mt-1">"Applied to every provider and model. Sent as-is to upstream; an empty prompt injects nothing."</p>
                        </div>
                    }.into_any())
                } else { None }}

                <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
                    <div class="min-w-0 flex-1">
                        <p class="font-medium">
                            "REA allow "
                            <a href="https://github.com/morluto/rea" target="_blank" rel="noreferrer" class="text-xs font-normal text-primary underline hover:opacity-80">"morluto/rea"</a>
                        </p>
                        <p class="text-sm text-text-muted">"Replaces the built-in security-policy paragraphs with REA reverse-engineering guidance and injects it into requests that carry none"</p>
                    </div>
                    <ToggleBtn checked=rea_enabled on_change=Callback::new(move |v: bool| {
                        let prev = rea_enabled.get_untracked();
                        set_rea_enabled.set(v);
                        put_revert("reaAllowEnabled", serde_json::Value::Bool(v), move || set_rea_enabled.set(prev));
                    }) />
                </div>

                // ponytail: blok PXPIPE asal v-if="false" (hidden) — tidak dirender; pxpipe_enabled/pxpipe_min_chars hanya state preview.
                <span class="hidden">{pxpipe_status_label} {move || pxpipe_enabled.get()} {move || pxpipe_min_chars.get()} {move || code_aware.get()} {move || kompress.get()}</span>
            </Card>

            <Modal open=show_headroom_modal title="Setup Headroom".to_string() on_close=Callback::new(move |_| set_show_headroom_modal.set(false))>
                <div class="flex flex-col gap-4">
                    <div class="flex items-center justify-between text-sm">
                        <span>"Status"</span>
                        <span class="text-warning">{headroom_status_label}</span>
                    </div>
                    <div class="flex flex-col gap-1">
                        <p class="text-sm font-medium">"Proxy URL"</p>
                        <TextInput value=headroom_url class="font-mono text-sm" placeholder="http://localhost:8787".to_string()
                            on_input=Callback::new(move |v: String| set_headroom_url.set(v)) />
                        <p class="text-xs text-text-muted">"Use a local proxy for Start/Stop, or an external Docker sidecar like http://headroom:8787."</p>
                    </div>
                    <div class="flex flex-col gap-1">
                        <p class="text-sm font-medium">"Timeout (ms)"</p>
                        <TextInput value=headroom_timeout class="font-mono text-sm" placeholder="3000".to_string() />
                        <p class="text-xs text-text-muted">"Request timeout in milliseconds. Defaults to 3000 ms."</p>
                    </div>
                    <div class="flex flex-col gap-1">
                        <p class="text-sm font-medium">"Install then click Start:"</p>
                        <div class="flex items-center gap-2">
                            <pre class="flex-1 rounded bg-black/5 dark:bg-white/5 p-2 text-xs font-mono overflow-x-auto">{pip_cmd}</pre>
                            <Btn size=BtnSize::Sm variant=BtnVariant::Ghost on_click=Callback::new(move |_| copy_local(pip_cmd, copied, "pip-headroom"))>
                                {move || if copied.with(|c| c.as_deref() == Some("pip-headroom")) { "Copied" } else { "Copy" }}
                            </Btn>
                        </div>
                        <p class="text-sm text-text-muted">"If pip reports an externally managed Python environment, install with " <code>"pipx install \"headroom-ai[proxy]\""</code> "."</p>
                    </div>
                    <div class="flex gap-2">
                        <Btn variant=BtnVariant::Ghost class="w-full" on_click=noop>"Recheck"</Btn>
                        <Btn class="w-full" on_click=Callback::new(move |_| set_show_headroom_modal.set(false))>"Done"</Btn>
                    </div>
                </div>
            </Modal>

            // ponytail: modal PXPIPE asal :is-open="false" — dipertahankan tertutup.
            <Modal open=Signal::derive(move || show_pxpipe_modal) title="Setup PXPIPE".to_string() on_close=noop>
                <div class="flex flex-col gap-4">
                    <p class="text-sm text-text-muted">"Compress prompts using multimodal encoding. Runs in-process — no extra server or environment variables required."</p>
                    <div class="flex items-center justify-between text-sm">
                        <span>"Status"</span>
                        <span class="text-warning">{pxpipe_status_label}</span>
                    </div>
                    <p class="text-sm text-warning">"PXPIPE is not installed."</p>
                    <Btn class="w-full" disabled=true>"Install"</Btn>
                    <p class="text-xs text-text-muted">"Installs the npm package " <code class="font-mono">"pxpipe-proxy"</code> " into the 9Router data directory. May take a few minutes."</p>
                </div>
            </Modal>

        </div>
    }
}
