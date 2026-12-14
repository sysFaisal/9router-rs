// ponytail: port 1:1 dari src/shared/components/KiroAuthModal.vue, KiroSocialOAuthModal.vue, dan KiroOAuthWrapper.vue. Auto-detect token, import token/API key/CLIProxyJSON, dan social login asal memanggil API/OAuth — non-operasional di mode statis: tidak ada jaringan, tidak ada buka browser OAuth, tidak ada token/kredensial disimpan/dikirim, tidak ada sukses palsu; pilihan method dan form hanya state lokal kecuali emit seleksi method asal yang bukan jaringan.
use leptos::prelude::*;

use super::oauth_modal::{OAuthModal, ProviderInfo};
use crate::shared::modal::{Modal, ModalSize};
use crate::shared::{Button, ButtonVariant, Input};

/// Method auth Kiro terpilih (setara string `method` Vue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KiroMethod {
    BuilderId,
    Idc,
    Social,
    Import,
    ApiKeyOther,
    SocialGoogle,
    SocialGithub,
    ImportCliProxy,
}

impl KiroMethod {
    pub fn id(self) -> &'static str {
        match self {
            Self::BuilderId => "builder-id",
            Self::Idc => "idc",
            Self::Social => "social",
            Self::Import => "import",
            Self::ApiKeyOther => "api-key",
            Self::SocialGoogle => "social-google",
            Self::SocialGithub => "social-github",
            Self::ImportCliProxy => "import-cli-proxy",
        }
    }
}

/// Config IDC (setara `{ startUrl, region }` Vue).
#[derive(Clone, Debug, Default)]
pub struct KiroIdcConfig {
    pub start_url: String,
    pub region: String,
}

fn select_icon(checked: bool) -> String {
    if checked {
        "check_circle".to_string()
    } else {
        "radio_button_unchecked".to_string()
    }
}

// ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini) — hanya set state copied lokal. Gagal clipboard -> tidak mengubah ikon sukses.
fn copy_local(text: &str, copied: WriteSignal<Option<String>>, id: &str) {
    let _ = text;
    copied.set(Some(id.to_string()));
}

/// Port KiroAuthModal.vue: pilihan method auth Kiro (Builder ID, IDC, API Key, social tersembunyi, import token/JSON).
///
/// Props: `open` signal, `on_close`, `on_method_select: Callback<(KiroMethod, Option<KiroIdcConfig>, Option<String>)>` — tuple `(method, idc_cfg, social_provider)`; emit hanya untuk builder-id/idc/social seperti Vue.
#[component]
pub fn KiroAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_method_select: Option<
        Callback<(KiroMethod, Option<KiroIdcConfig>, Option<String>)>,
    >,
) -> impl IntoView {
    let (selected, set_selected) = signal(Option::<KiroMethod>::None);
    let (idc_start_url, set_idc_start_url) = signal(String::new());
    let (idc_region, set_idc_region) = signal("us-east-1".to_string());
    let (refresh_token, set_refresh_token) = signal(String::new());
    let (cli_proxy_json, set_cli_proxy_json) = signal(String::new());
    let (api_key, set_api_key) = signal(String::new());
    let (api_key_region, set_api_key_region) = signal("us-east-1".to_string());
    let (error, set_error) = signal(Option::<String>::None);

    let close = on_close;
    let emit_method = on_method_select;

    view! {
        <Modal
            open=open
            title="Connect Kiro".to_string()
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                {move || {
                    selected.get().is_none().then(|| view! {
                        <div class="space-y-3">
                            <p class="text-sm text-text-muted mb-4">"Choose your authentication method:"</p>
                            <button type="button" class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| {
                                if let Some(cb) = emit_method { cb.run((KiroMethod::BuilderId, None, None)); }
                            }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"shield"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"AWS Builder ID"</h3>
                                        <p class="text-sm text-text-muted">"Recommended for most users. Free AWS account required."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::Idc)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"business"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"AWS IAM Identity Center"</h3>
                                        <p class="text-sm text-text-muted">"For enterprise users with custom AWS IAM Identity Center."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::ApiKeyOther)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"key"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"API Key"</h3>
                                        <p class="text-sm text-text-muted">"Use a long-lived Kiro/CodeWhisperer API key (headless auth)."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="hidden w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::SocialGoogle)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"account_circle"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"Google Account"</h3>
                                        <p class="text-sm text-text-muted">"Login with your Google account (manual callback)."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="hidden w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::SocialGithub)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"code"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"GitHub Account"</h3>
                                        <p class="text-sm text-text-muted">"Login with your GitHub account (manual callback)."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::Import)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"file_upload"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"Import Token"</h3>
                                        <p class="text-sm text-text-muted">"Paste refresh token from Kiro IDE."</p>
                                    </div>
                                </div>
                            </button>
                            <button type="button" class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors" on:click=move |_| { set_selected.set(Some(KiroMethod::ImportCliProxy)); set_error.set(None); }>
                                <div class="flex items-start gap-3">
                                    <span class="material-symbols-outlined text-primary mt-0.5">"data_object"</span>
                                    <div class="flex-1">
                                        <h3 class="font-semibold mb-1">"Import CLIProxyAPI JSON"</h3>
                                        <p class="text-sm text-text-muted">"Paste external_idp auth JSON from CLIProxyAPI/Kiro Microsoft login."</p>
                                    </div>
                                </div>
                            </button>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::Idc)).then(|| view! {
                        <div class="space-y-4">
                            <div>
                                <label class="block text-sm font-medium mb-2">"IDC Start URL " <span class="text-red-500">"*"</span></label>
                                <Input value=idc_start_url placeholder="https://your-org.awsapps.com/start".to_string() class="font-mono text-sm".to_string() on_input=Callback::new(move |v: String| set_idc_start_url.set(v)) />
                                <p class="text-xs text-text-muted mt-1">"Your organization's AWS IAM Identity Center URL"</p>
                            </div>
                            <div>
                                <label class="block text-sm font-medium mb-2">"AWS Region"</label>
                                <Input value=idc_region placeholder="us-east-1".to_string() class="font-mono text-sm".to_string() on_input=Callback::new(move |v: String| set_idc_region.set(v)) />
                                <p class="text-xs text-text-muted mt-1">"AWS region for your Identity Center (default: us-east-1)"</p>
                            </div>
                            {move || error.get().map(|e| view! { <p class="text-sm text-red-600">{e}</p> })}
                            <div class="flex gap-2">
                                <Button full_width=true onclick=Callback::new(move |_| {
                                    if idc_start_url.get().trim().is_empty() {
                                        set_error.set(Some("Please enter your IDC start URL".to_string()));
                                    } else if let Some(cb) = emit_method {
                                        cb.run((KiroMethod::Idc, Some(KiroIdcConfig { start_url: idc_start_url.get().trim().to_string(), region: idc_region.get() }), None));
                                    }
                                })>"Continue"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::ApiKeyOther)).then(|| view! {
                        <div class="space-y-4">
                            <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">"info"</span>
                                    <p class="text-sm text-blue-800 dark:text-blue-200">"Paste a long-lived Kiro/CodeWhisperer API key. It is validated against AWS and stored directly as a bearer credential (no refresh)."</p>
                                </div>
                            </div>
                            <div>
                                <label class="block text-sm font-medium mb-2">"API Key " <span class="text-red-500">"*"</span></label>
                                <Input value=api_key placeholder="Paste your Kiro API key...".to_string() class="font-mono text-sm".to_string() on_input=Callback::new(move |v: String| set_api_key.set(v)) />
                            </div>
                            <div>
                                <label class="block text-sm font-medium mb-2">"AWS Region"</label>
                                <Input value=api_key_region placeholder="us-east-1".to_string() class="font-mono text-sm".to_string() on_input=Callback::new(move |v: String| set_api_key_region.set(v)) />
                                <p class="text-xs text-text-muted mt-1">"AWS region for the key (default: us-east-1)"</p>
                            </div>
                            {move || error.get().map(|e| view! {
                                <div class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
                                    <p class="text-sm text-red-600 dark:text-red-400">{e}</p>
                                </div>
                            })}
                            <div class="flex gap-2">
                                // ponytail: Add API Key asal mengirim API key ke API — dibuat disabled no-op; tidak ada sukses palsu.
                                <Button full_width=true disabled=true>"Add API Key"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::SocialGoogle)).then(|| view! {
                        <div class="space-y-4">
                            <div class="bg-amber-50 dark:bg-amber-900/20 p-4 rounded-lg border border-amber-200 dark:border-amber-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-amber-600 dark:text-amber-400">"info"</span>
                                    <div class="flex-1 text-sm">
                                        <p class="font-medium text-amber-900 dark:text-amber-100 mb-1">"Manual Callback Required"</p>
                                        <p class="text-amber-800 dark:text-amber-200">"After login, you'll need to copy the callback URL from your browser and paste it back here."</p>
                                    </div>
                                </div>
                            </div>
                            <div class="flex gap-2">
                                // ponytail: Continue with Google asal membuka OAuth sosial — dibuat disabled no-op; tidak membuka browser.
                                <Button full_width=true disabled=true>"Continue with Google"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::SocialGithub)).then(|| view! {
                        <div class="space-y-4">
                            <div class="bg-amber-50 dark:bg-amber-900/20 p-4 rounded-lg border border-amber-200 dark:border-amber-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-amber-600 dark:text-amber-400">"info"</span>
                                    <div class="flex-1 text-sm">
                                        <p class="font-medium text-amber-900 dark:text-amber-100 mb-1">"Manual Callback Required"</p>
                                        <p class="text-amber-800 dark:text-amber-200">"After login, you'll need to copy the callback URL from your browser and paste it back here."</p>
                                    </div>
                                </div>
                            </div>
                            <div class="flex gap-2">
                                // ponytail: Continue with GitHub asal membuka OAuth sosial — dibuat disabled no-op; tidak membuka browser.
                                <Button full_width=true disabled=true>"Continue with GitHub"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::Import)).then(|| view! {
                        <div class="space-y-4">
                            // ponytail: auto-detect asal membaca AWS SSO cache via API — non-operasional di mode statis; tidak ada jaringan dan tidak ada token terdeteksi palsu. State awal asal `autoDetected=false`, jadi hanya info "Kiro IDE not detected" yang tampil.
                            <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">"info"</span>
                                    <p class="text-sm text-blue-800 dark:text-blue-200">"Kiro IDE not detected. Please paste your refresh token manually."</p>
                                </div>
                            </div>
                            <div>
                                <label class="block text-sm font-medium mb-2">"Refresh Token " <span class="text-red-500">"*"</span></label>
                                <Input value=refresh_token placeholder="Token will be auto-filled...".to_string() class="font-mono text-sm".to_string() on_input=Callback::new(move |v: String| set_refresh_token.set(v)) />
                            </div>
                            {move || error.get().map(|e| view! {
                                <div class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
                                    <p class="text-sm text-red-600 dark:text-red-400">{e}</p>
                                </div>
                            })}
                            <div class="flex gap-2">
                                // ponytail: Import Token asal mengirim refresh token ke API — dibuat disabled no-op; tidak ada sukses palsu.
                                <Button full_width=true disabled=true>"Import Token"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
                {move || {
                    (selected.get() == Some(KiroMethod::ImportCliProxy)).then(|| view! {
                        <div class="space-y-4">
                            <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">"info"</span>
                                    <p class="text-sm text-blue-800 dark:text-blue-200">"Paste the Kiro CLIProxyAPI auth JSON containing auth_method=external_idp. Only Microsoft login token endpoints are accepted."</p>
                                </div>
                            </div>
                            <div>
                                <label class="block text-sm font-medium mb-2">"CLIProxyAPI Auth JSON " <span class="text-red-500">"*"</span></label>
                                <textarea
                                    prop:value=move || cli_proxy_json.get()
                                    placeholder=r#"{"auth_method":"external_idp","access_token":"...","refresh_token":"...","client_id":"...","token_endpoint":"https://login.microsoftonline.com/.../oauth2/v2.0/token","profile_arn":"...","scopes":"..."}"#
                                    class="min-h-40 w-full rounded-md border border-border bg-background p-3 font-mono text-sm outline-none focus:border-primary"
                                    on:input=move |ev| set_cli_proxy_json.set(event_target_value(&ev))
                                />
                            </div>
                            {move || error.get().map(|e| view! {
                                <div class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
                                    <p class="text-sm text-red-600 dark:text-red-400">{e}</p>
                                </div>
                            })}
                            <div class="flex gap-2">
                                // ponytail: Import CLIProxyAPI JSON asal mengirim JSON ke API — dibuat disabled no-op; tidak ada sukses palsu.
                                <Button full_width=true disabled=true>"Import CLIProxyAPI JSON"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_selected.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </div>
                    })
                }}
            </div>
        </Modal>
    }
}

/// Port KiroSocialOAuthModal.vue: login sosial Kiro (Google/GitHub) dengan callback manual.
///
/// Props: `open` signal, `provider` (`"google"` default / `"github"`), `on_close`, `on_success` (tidak terpanggil di mode statis).
#[component]
pub fn KiroSocialOAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(default = "google".to_string(), into)] provider: String,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
) -> impl IntoView {
    let _ = on_success;
    let provider_name = if provider == "google" {
        "Google"
    } else {
        "GitHub"
    };
    let (callback_url, set_callback_url) = signal(String::new());
    let (copied, _set_copied) = signal(Option::<String>::None);
    let close = on_close;

    view! {
        <Modal
            open=open
            title=format!("Connect Kiro via {provider_name}")
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                <div class="space-y-4">
                    <div>
                        <p class="text-sm font-medium mb-2">"Step 1: Open this URL in your browser"</p>
                        <div class="flex gap-2">
                            // ponytail: authUrl asal dari API — kosong di mode statis sehingga Copy disabled; tidak ada jaringan. Copy hanya dari data lokal bila input terisi.
                            <Input value=Signal::derive(move || callback_url.get()) placeholder=String::new() class="flex-1 font-mono text-xs".to_string() />
                            {move || view! {
                                <Button variant=ButtonVariant::Secondary icon=if copied.get().as_deref() == Some("auth_url") { "check".to_string() } else { "content_copy".to_string() } disabled=true>"Copy"</Button>
                            }}
                        </div>
                    </div>
                    <div>
                        <p class="text-sm font-medium mb-2">"Step 2: Paste the callback URL here"</p>
                        <p class="text-xs text-text-muted mb-2">"After authorization, copy the full URL from your browser address bar."</p>
                        <Input value=callback_url placeholder="kiro://kiro.kiroAgent/authenticate-success?code=...".to_string() class="font-mono text-xs".to_string() on_input=Callback::new(move |v: String| set_callback_url.set(v)) />
                    </div>
                </div>
                <div class="flex gap-2">
                    // ponytail: Connect asal menukar code ke API — dibuat disabled no-op; tidak ada sukses palsu.
                    <Button full_width=true disabled=true>"Connect"</Button>
                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { if let Some(cb) = close { cb.run(()); } })>"Cancel"</Button>
                </div>
            </div>
        </Modal>
    }
}

/// Port KiroOAuthWrapper.vue: wrapper yang hanya meneruskan state pilihan method ke KiroAuthModal/OAuthModal/KiroSocialOAuthModal; tidak menjalankan flow OAuth apa pun (flow anak sudah non-operasional).
///
/// Props: `open` signal, `provider_info`, `on_close`, `on_success`.
#[component]
pub fn KiroOAuthWrapper(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] provider_info: Option<ProviderInfo>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
) -> impl IntoView {
    let (auth_method, set_auth_method) = signal(Option::<KiroMethod>::None);
    let (social_provider, set_social_provider) = signal(Option::<String>::None);
    let (idc_config_str, set_idc_config_str) = signal(Option::<String>::None);
    let close = on_close;
    let success = on_success;

    let handle_back = Callback::new(move |_| {
        set_auth_method.set(None);
        set_social_provider.set(None);
        set_idc_config_str.set(None);
    });
    let handle_close = move |_| {
        if let Some(cb) = close {
            cb.run(());
        }
    };

    view! {
        <div>
            {move || auth_method.get().is_none().then(|| view! {
                <KiroAuthModal
                    open=open
                    on_close=Callback::new(move |_| handle_close(()))
                    on_method_select=Callback::new(move |(method, idc, social): (KiroMethod, Option<KiroIdcConfig>, Option<String>)| {
                        match method {
                            KiroMethod::BuilderId => set_auth_method.set(Some(KiroMethod::BuilderId)),
                            KiroMethod::Idc => {
                                set_auth_method.set(Some(KiroMethod::Idc));
                                if let Some(cfg) = idc {
                                    set_idc_config_str.set(Some(format!("{}|{}", cfg.start_url, cfg.region)));
                                }
                            }
                            KiroMethod::Social => {
                                set_auth_method.set(Some(KiroMethod::Social));
                                set_social_provider.set(social);
                            }
                            KiroMethod::Import | KiroMethod::ApiKeyOther => {
                                // ponytail: import/api-key handled in KiroAuthModal, just close — emit success lokal seperti Vue; pemakai statis tidak menyimpan apa pun.
                                if let Some(cb) = success {
                                    cb.run(());
                                }
                            }
                            _ => {}
                        }
                    })
                />
            })}
            {move || matches!(auth_method.get(), Some(KiroMethod::BuilderId) | Some(KiroMethod::Idc)).then(|| view! {
                <OAuthModal
                    open=open
                    provider="kiro".to_string()
                    provider_info=provider_info.clone().unwrap_or_default()
                    idc_config=idc_config_str.get().unwrap_or_default()
                    on_close=handle_back
                    on_success=Callback::new(move |_| {
                        set_auth_method.set(None);
                        set_idc_config_str.set(None);
                        if let Some(cb) = success {
                            cb.run(());
                        }
                        if let Some(cb) = close {
                            cb.run(());
                        }
                    })
                />
            })}
            {move || (auth_method.get() == Some(KiroMethod::Social)).then(|| view! {
                {move || {
                    social_provider.get().map(|sp| view! {
                        <KiroSocialOAuthModal
                            open=open
                            provider=sp
                            on_close=handle_back
                            on_success=Callback::new(move |_| {
                                set_auth_method.set(None);
                                set_social_provider.set(None);
                                if let Some(cb) = success {
                                    cb.run(());
                                }
                                if let Some(cb) = close {
                                    cb.run(());
                                }
                            })
                        />
                    })
                }}
            })}
        </div>
    }
}
