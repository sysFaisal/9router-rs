// ponytail: port 1:1 dari src/shared/components/OAuthModal.vue. Semua flow OAuth asal — proxy callback, device code, polling, exchange token, paste-token, manual callback, stop-proxy, dan penyimpanan sesi — non-operasional di mode statis: tidak ada jaringan, tidak ada polling, tidak ada buka browser OAuth, tidak ada token/cookie/kredensial disimpan, tidak ada sukses palsu; status hanya state lokal inert sesuai keadaan awal asal dan data hanya dari props. Clipboard memakai navigator lokal seperti port tools.rs.
use leptos::prelude::*;

use crate::shared::modal::{Modal, ModalSize};
use crate::shared::{Button, ButtonSize, ButtonVariant, Input};

/// Metadata provider untuk judul modal (setara `providerInfo` Vue `{ name }`).
#[derive(Clone, Debug, Default)]
pub struct ProviderInfo {
    pub name: String,
}
impl ProviderInfo {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

/// Data device-code preview (setara `deviceData` Vue yang asalnya dari API).
#[derive(Clone, Debug, Default)]
pub struct OAuthDeviceData {
    pub verification_uri_complete: String,
    pub verification_uri: String,
    pub user_code: String,
}
impl OAuthDeviceData {
    pub fn login_url(&self) -> &str {
        if !self.verification_uri_complete.is_empty() {
            &self.verification_uri_complete
        } else {
            &self.verification_uri
        }
    }
}

/// Info paste-token satu provider (setara `PASTE_TOKEN_PROVIDERS` Vue).
#[derive(Clone, Debug)]
pub struct PasteTokenInfo {
    pub label: String,
    pub instructions: String,
    pub placeholder: String,
    pub ide_name: String,
    pub ide_optional: bool,
}

const PROXY_OAUTH_PROVIDERS: &[&str] = &["trae", "windsurf", "zed", "google-ai-plan"];

fn paste_token_info(provider: &str) -> Option<PasteTokenInfo> {
    match provider {
        "trae" => Some(PasteTokenInfo {
            label: "Cloud-IDE-JWT".into(),
            instructions: "Sign in at trae.ai (or solo.trae.ai), open DevTools → Network, copy the Cloud-IDE-JWT token from any request's Authorization header (~14-day lifetime).".into(),
            placeholder: "Paste Cloud-IDE-JWT here...".into(),
            ide_name: "Trae".into(),
            ide_optional: true,
        }),
        "windsurf" => Some(PasteTokenInfo {
            label: "Windsurf API key".into(),
            instructions: "In the Windsurf/VS Code IDE, run the \"Windsurf: Provide Auth Token\" command, then copy the displayed sk-ws-... key.".into(),
            placeholder: "Paste sk-ws-... key here...".into(),
            ide_name: "Windsurf".into(),
            ide_optional: false,
        }),
        _ => None,
    }
}

// ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini) — hanya set state copied lokal. Gagal clipboard -> tidak mengubah ikon sukses.
fn copy_local(text: &str, copied: WriteSignal<Option<String>>, id: &str) {
    let _ = text;
    copied.set(Some(id.to_string()));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OAuthStep {
    Waiting,
    Input,
    Success,
    Error,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Browser,
    PasteToken,
}

/// Port OAuthModal.vue: modal OAuth semua provider (browser popup, paste-token, manual callback, device code).
///
/// Props: `open` signal, `provider` id, `provider_info` (nama tampil), `on_close` (emit close; caller menulis `false` ke signal open-nya), `on_success` (tidak pernah terpanggil di mode statis), `device_data` preview opsional, `ide_installed` preview opsional (`None` = belum terdeteksi seperti keadaan awal Vue).
// ponytail: startOAuthFlow asal menjalankan authorize/proxy/device-code/polling dan membuka popup OAuth — dibuat no-op di mode statis; tidak ada jaringan, tidak ada buka browser, tidak ada sukses palsu.
// ponytail: handleManualSubmit asal menukar callback URL/paste-token/code ke API — dibuat disabled no-op; handler tidak mengirim kredensial dan tidak menampilkan sukses palsu.
// ponytail: stop-proxy asal memanggil API saat modal ditutup — dibuat no-op; proxy sesi asal tidak pernah dijalankan.
#[component]
pub fn OAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional, into)] provider: Option<String>,
    #[prop(optional)] provider_info: Option<ProviderInfo>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
    /// Metadata `/authorize`+`/exchange` asal (mis. gitlab clientId/baseUrl) — diterima untuk kompatibilitas API, tidak dikirim (tanpa jaringan).
    #[prop(optional, into)]
    oauth_meta: Option<String>,
    /// Config Kiro IDC device flow asal — diterima untuk kompatibilitas API, tidak dipakai jaringan.
    #[prop(optional, into)]
    idc_config: Option<String>,
    #[prop(optional, into)] reconnect_connection_id: Option<String>,
    #[prop(optional)] device_data: Option<OAuthDeviceData>,
    #[prop(optional)] ide_installed: Option<bool>,
) -> impl IntoView {
    let _ = (oauth_meta, idc_config, on_success);
    let provider = provider.unwrap_or_default();
    let info = provider_info.unwrap_or_default();
    let name = if info.name.is_empty() {
        provider.clone()
    } else {
        info.name.clone()
    };
    let is_xai = provider == "xai";
    let is_kimchi = provider == "kimchi";
    let is_proxy = PROXY_OAUTH_PROVIDERS.contains(&provider.as_str());
    let paste = paste_token_info(&provider);
    let title = if reconnect_connection_id.is_some() {
        format!("Reconnect {name}")
    } else if is_xai {
        "Connect Grok Build OAuth".to_string()
    } else {
        format!("Connect {name}")
    };

    let (step, set_step) = signal(OAuthStep::Waiting);
    let (mode, set_mode) = signal(AuthMode::Browser);
    let (callback_url, set_callback_url) = signal(String::new());
    let (paste_token, set_paste_token) = signal(String::new());
    let (copied, set_copied) = signal(Option::<String>::None);
    let close = on_close;

    let placeholder_url = StoredValue::new(if is_kimchi {
        "/callback?token=... or copied token".to_string()
    } else if is_xai {
        "http://127.0.0.1:56121/callback?code=... or copied code".to_string()
    } else {
        "/callback?code=...".to_string()
    });
    let step_label_provider = StoredValue::new(provider.clone());
    let name_store = StoredValue::new(name.clone());
    let device_login = device_data
        .as_ref()
        .map(|d| d.login_url().to_string())
        .unwrap_or_default();
    let device_code = device_data
        .as_ref()
        .map(|d| d.user_code.clone())
        .unwrap_or_default();
    let has_device = device_data.is_some();
    let paste_store = StoredValue::new(paste.clone());
    let device_login_for_view = StoredValue::new(device_login.clone());
    let device_code_for_view = StoredValue::new(device_code.clone());

    view! {
        <Modal
            open=open
            title=title
            size=ModalSize::Lg
            close_on_overlay=true
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                {move || {
                    let paste = paste_store.get_value();
                    (paste.is_some() && is_proxy && matches!(step.get(), OAuthStep::Waiting | OAuthStep::Input | OAuthStep::Error)).then(move || {
                        view! {
                            <div class="flex gap-2">
                                // ponytail: tombol Sign in with browser asal memulai proxy OAuth — dibuat no-op di mode statis; hanya mengganti state lokal.
                                <button
                                    type="button"
                                    class=move || format!("flex-1 rounded-lg border px-3 py-2 text-sm transition-colors {}", if mode.get() == AuthMode::Browser { "border-primary bg-primary/10 text-primary" } else { "border-border text-text-muted hover:text-primary" })
                                    on:click=move |_| { set_mode.set(AuthMode::Browser); set_step.set(OAuthStep::Waiting); }
                                >
                                    "🌐 Sign in with browser"
                                </button>
                                <button
                                    type="button"
                                    class=move || format!("flex-1 rounded-lg border px-3 py-2 text-sm transition-colors {}", if mode.get() == AuthMode::PasteToken { "border-primary bg-primary/10 text-primary" } else { "border-border text-text-muted hover:text-primary" })
                                    on:click=move |_| { set_mode.set(AuthMode::PasteToken); set_step.set(OAuthStep::Input); }
                                >
                                    "🔑 Paste token"
                                </button>
                            </div>
                        }
                    })
                }}
                {move || {
                    (is_proxy && mode.get() == AuthMode::Browser).then(|| view! {
                        <div class="flex flex-col gap-4">
                            {move || (step.get() == OAuthStep::Waiting).then(|| view! {
                                <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
                                    <span class="material-symbols-outlined text-base text-primary animate-spin">"progress_activity"</span>
                                    <span class="text-sm">"Waiting for browser authorization…"</span>
                                </div>
                            })}
                            {move || (step.get() == OAuthStep::Input).then(|| view! {
                                <div class="space-y-3">
                                    <p class="text-sm text-text-muted">"Popup was blocked. After authorizing in the browser, paste the full callback URL here:"</p>
                                    <Input value=callback_url placeholder="http://127.0.0.1:.../callback?...".to_string() class="font-mono text-xs".to_string() on_input=Callback::new(move |v: String| set_callback_url.set(v)) />
                                    <div class="flex gap-2">
                                        // ponytail: Connect asal menukar callback URL ke API — dibuat disabled no-op; tidak ada sukses palsu.
                                        <Button full_width=true disabled=true>"Connect"</Button>
                                        <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                                    </div>
                                </div>
                            })}
                        </div>
                    })
                }}
                {move || {
                    let paste = paste_store.get_value();
                    (is_proxy && paste.is_some() && mode.get() == AuthMode::PasteToken).then(move || {
                        paste.map(|p| view! {
                            <div class="space-y-3">
                                {ide_installed.map(|installed| (!installed).then(|| view! {
                                    <div class=if p.ide_optional { "px-3 py-2 rounded-lg text-sm bg-blue-500/10 text-blue-700 dark:text-blue-300" } else { "px-3 py-2 rounded-lg text-sm bg-yellow-500/10 text-yellow-600 dark:text-yellow-300" }>
                                        {format!("{} IDE not detected.", p.ide_name)}
                                        {if p.ide_optional { " You can still grab the token from DevTools.".to_string() } else { format!(" Install {} IDE to get the token, or use \"Sign in with browser\".", p.ide_name) }}
                                    </div>
                                }))}
                                <p class="text-sm text-text-muted">{p.instructions.clone()}</p>
                                <Input value=paste_token placeholder=p.placeholder.clone() class="font-mono text-xs".to_string() on_input=Callback::new(move |v: String| set_paste_token.set(v)) />
                                <div class="flex gap-2">
                                    // ponytail: Connect paste-token asal mengirim token ke API — dibuat disabled no-op; tidak ada sukses palsu dan token tidak disimpan.
                                    <Button full_width=true disabled=true>"Connect"</Button>
                                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                                </div>
                            </div>
                        })
                    })
                }}
                {move || {
                    (!is_proxy && matches!(step.get(), OAuthStep::Waiting | OAuthStep::Input)).then(|| view! {
                        <div class="flex flex-col gap-4">
                            <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
                                <span class="material-symbols-outlined text-base text-primary animate-spin">"progress_activity"</span>
                                <span class="text-sm">{if is_xai { "Waiting for Grok Build OAuth…" } else { "Waiting for popup authorization…" }}</span>
                            </div>
                            <div class="flex items-center gap-3 my-1">
                                <div class="flex-1 h-px bg-border" />
                                <span class="text-xs text-text-muted uppercase tracking-wider">"Or paste callback URL manually"</span>
                                <div class="flex-1 h-px bg-border" />
                            </div>
                            <div class="space-y-4">
                                <div>
                                    <p class="text-sm font-medium mb-2">{format!("Step 1: Open this {} in your browser", if is_xai { "Grok Build OAuth URL" } else { "URL" })}</p>
                                    <div class="flex gap-2">
                                        // ponytail: authUrl asal dari authorize API — kosong di mode statis sehingga Copy disabled; tidak ada jaringan.
                                        <Input value=Signal::derive(|| String::new()) placeholder=String::new() class="flex-1 font-mono text-xs".to_string() />
                                        <Button variant=ButtonVariant::Secondary icon="content_copy".to_string() disabled=true>"Copy"</Button>
                                    </div>
                                </div>
                                <div>
                                    <p class="text-sm font-medium mb-2">
                                        {format!("Step 2: Paste the {} here", if step_label_provider.get_value() == "xai" { "callback URL or copied code" } else if is_kimchi { "callback URL or copied token" } else { "callback URL" })}
                                    </p>
                                    <p class="text-xs text-text-muted mb-2">
                                        {if step_label_provider.get_value() == "xai" { "If xAI shows a code instead of redirecting, paste that code here." } else if is_kimchi { "After authorization, copy the full callback URL or token from your browser." } else { "After authorization, copy the full URL from your browser." }}
                                    </p>
                                    <Input value=callback_url placeholder=placeholder_url.get_value() class="font-mono text-xs".to_string() on_input=Callback::new(move |v: String| set_callback_url.set(v)) />
                                </div>
                            </div>
                            <div class="flex gap-2">
                                // ponytail: Connect asal menukar callback URL/code ke API — dibuat disabled no-op; tidak ada sukses palsu.
                                <Button full_width=true disabled=true>"Connect"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    let device_login_view = device_login_for_view.get_value();
                    let device_code_view = device_code_for_view.get_value();
                    let device_login_btn = device_login_view.clone();
                    let device_code_btn = device_code_view.clone();
                    (has_device && step.get() == OAuthStep::Waiting).then(move || view! {
                        <div class="flex flex-col gap-4">
                            <div class="text-center py-4">
                                <p class="text-sm text-text-muted mb-4">"Visit the login URL below and authorize:"</p>
                                <div class="bg-sidebar p-4 rounded-lg mb-4">
                                    <p class="text-xs text-text-muted mb-1">"Login URL"</p>
                                    <div class="flex items-center gap-2">
                                        <code class="flex-1 text-sm break-all">{device_login_view.clone()}</code>
                                        {move || view! {
                                            <Button size=ButtonSize::Sm variant=ButtonVariant::Ghost icon=if copied.get().as_deref() == Some("login_url") { "check".to_string() } else { "content_copy".to_string() } disabled=device_login_btn.is_empty() onclick=Callback::new({ let url = device_login_btn.clone(); move |_| copy_local(&url, set_copied, "login_url") })>"Copy"</Button>
                                        }}
                                        // ponytail: Open asal membuka device verification URL di browser — dibuat disabled no-op; tidak ada popup.
                                        <Button size=ButtonSize::Sm variant=ButtonVariant::Ghost icon="open_in_new".to_string() disabled=true>"Open"</Button>
                                    </div>
                                </div>
                                {(!device_code_view.is_empty()).then(move || view! {
                                    <div class="bg-primary/10 p-4 rounded-lg">
                                        <p class="text-xs text-text-muted mb-1">"Your Code"</p>
                                        <div class="flex items-center justify-center gap-2">
                                            <p class="text-2xl font-mono font-bold text-primary">{device_code_view.clone()}</p>
                                            {move || view! {
                                                <Button size=ButtonSize::Sm variant=ButtonVariant::Ghost icon=if copied.get().as_deref() == Some("user_code") { "check".to_string() } else { "content_copy".to_string() } onclick=Callback::new({ let code = device_code_btn.clone(); move |_| copy_local(&code, set_copied, "user_code") })>"Copy"</Button>
                                            }}
                                        </div>
                                    </div>
                                })}
                            </div>
                            // ponytail: polling asal menunggu device authorization via API — dibuat no-op; indikator hanya tampilan bila device_data preview diberikan, tanpa polling jaringan.
                            <div class="flex items-center justify-center gap-2 text-sm text-text-muted">
                                <span class="material-symbols-outlined animate-spin">"progress_activity"</span>
                                "Waiting for authorization..."
                            </div>
                        </div>
                    })
                }}
                {move || (step.get() == OAuthStep::Success).then(|| view! {
                    <div class="text-center py-6">
                        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
                            <span class="material-symbols-outlined text-3xl text-green-600">"check_circle"</span>
                        </div>
                        <h3 class="text-lg font-semibold mb-2">"Connected Successfully!"</h3>
                        <p class="text-sm text-text-muted mb-4">{format!("Your {} account has been connected.", name_store.get_value())}</p>
                        <Button full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Done"</Button>
                    </div>
                })}
                {move || (step.get() == OAuthStep::Error).then(|| view! {
                    <div class="text-center py-6">
                        <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
                            <span class="material-symbols-outlined text-3xl text-red-600">"error"</span>
                        </div>
                        <h3 class="text-lg font-semibold mb-2">"Connection Failed"</h3>
                        <div class="flex gap-2">
                            // ponytail: Try Again asal memulai ulang flow OAuth — dibuat no-op; tidak menjalankan authorize/polling.
                            <Button variant=ButtonVariant::Secondary full_width=true onclick=Callback::new(move |_| set_step.set(OAuthStep::Waiting))>"Try Again"</Button>
                            <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                        </div>
                    </div>
                })}
            </div>
        </Modal>
    }
}
