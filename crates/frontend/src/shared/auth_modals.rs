// ponytail: port 1:1 dari src/shared/components/CursorAuthModal.vue, GitLabAuthModal.vue, IFlowCookieModal.vue, XiaomiMimoAuthModal.vue, dan ZedAuthModal.vue. Auto-detect/import/login/OAuth/polling asal semuanya memanggil API atau membuka browser — non-operasional di mode statis: tidak ada jaringan, tidak ada polling, tidak ada buka browser, tidak ada token/cookie/kredensial disimpan/dikirim, tidak ada sukses palsu; form hanya state lokal. Tindakan asal yang mengirim kredensial dibuat disabled/no-op berponytail; validator lokal Vue dipertahankan hanya pada handler yang juga disabled di Vue asal.
use leptos::prelude::*;

use super::button::{Button, ButtonVariant};
use super::input::Input;
use super::modal::{Modal, ModalSize};

fn handle_close(on_close: &Option<Callback<()>>) {
    if let Some(cb) = on_close {
        cb.run(());
    }
}

// ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini, pola sama dashboard/tools.rs) — hanya set state copied lokal.
fn copy_local(text: &str, copied: RwSignal<Option<String>>, id: &str) {
    let _ = text;
    copied.set(Some(id.to_string()));
}

// ---------------------------------------------------------------------------
// CursorAuthModal
// ---------------------------------------------------------------------------

/// Port CursorAuthModal.vue: modal connect Cursor IDE (auto-detect + paste token).
///
/// Props: `open` signal, `on_close` (caller menulis `false` ke signal-nya),
/// `on_success` (tidak pernah terpanggil di mode statis).
// ponytail: auto-detect asal membaca database Cursor IDE via API — dibuat no-op di mode statis; tidak ada jaringan dan tidak ada token yang diisi otomatis.
// ponytail: import asal mengirim accessToken/machineId ke API — dibuat disabled no-op di mode statis; handler tidak mengirim token dan tidak menampilkan sukses palsu.
#[component]
pub fn CursorAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
) -> impl IntoView {
    let _ = on_success;
    let (access_token, set_access_token) = signal(String::new());
    let (machine_id, set_machine_id) = signal(String::new());
    let (error, set_error) = signal(Option::<String>::None);

    // ponytail: validator lokal dipertahankan dari Vue asal; tombol Import tetap disabled sehingga handler ini tidak pernah mengeksekusi jaringan.
    let import_click = Callback::new(move |_| {
        if access_token.get_untracked().trim().is_empty() {
            set_error.set(Some("Please enter an access token".to_string()));
        } else if machine_id.get_untracked().trim().is_empty() {
            set_error.set(Some("Please enter a machine ID".to_string()));
        }
    });

    view! {
        <Modal
            open=open
            title="Connect Cursor IDE".to_string()
            on_close=Callback::new(move |_| handle_close(&on_close))
        >
            <div class="flex flex-col gap-4">
                <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
                    <div class="flex gap-2">
                        <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">"info"</span>
                        <p class="text-sm text-blue-800 dark:text-blue-200">
                            "Cursor IDE not detected. Please paste your tokens manually."
                        </p>
                    </div>
                </div>

                <div>
                    <label class="block text-sm font-medium mb-2" for="cursor-access-token">
                        "Access Token " <span class="text-red-500">"*"</span>
                    </label>
                    <textarea
                        id="cursor-access-token"
                        rows=3
                        placeholder="Access token will be auto-filled..."
                        class="w-full px-3 py-2 text-sm font-mono border border-border rounded-lg bg-background focus:outline-none focus:border-primary resize-none"
                        prop:value=move || access_token.get()
                        on:input=move |ev| set_access_token.set(event_target_value(&ev))
                    />
                </div>

                <div>
                    <label class="block text-sm font-medium mb-2" for="cursor-machine-id">
                        "Machine ID " <span class="text-red-500">"*"</span>
                    </label>
                    <Input
                        id="cursor-machine-id".to_string()
                        value=machine_id
                        placeholder="Machine ID will be auto-filled...".to_string()
                        input_class="font-mono text-sm".to_string()
                        on_input=Callback::new(move |v: String| set_machine_id.set(v))
                    />
                </div>

                {move || {
                    error.get().map(|e| view! {
                        <div class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
                            <p class="text-sm text-red-600 dark:text-red-400">{e}</p>
                        </div>
                    })
                }}

                <div class="flex gap-2">
                    // ponytail: Import Token asal mengirim token ke API — dibuat disabled no-op di mode statis; tidak ada sukses palsu.
                    <Button full_width=true disabled=true onclick=import_click>"Import Token"</Button>
                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| handle_close(&on_close))>"Cancel"</Button>
                </div>
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// GitLabAuthModal
// ---------------------------------------------------------------------------

const GITLAB_COM: &str = "https://gitlab.com";

// ponytail: redirect URI asal membaca window.location — di mode statis hanya string contoh lokal, tanpa membuka OAuth.
fn gitlab_redirect_uri() -> &'static str {
    "http://localhost/callback"
}

/// Mode pilihan GitLabAuthModal (setara `mode` Vue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GitLabMode {
    OAuth,
    Pat,
}

/// Port GitLabAuthModal.vue: modal Connect GitLab Duo (pilih OAuth App / PAT).
///
/// Props: `open` signal, `on_close`, `on_success` (tidak pernah terpanggil).
// ponytail: OAuth PKCE asal membuka OAuthModal untuk alur authorize — dibuat no-op di mode statis; tidak membuka browser OAuth dan tidak ada sukses palsu. Sub-modal OAuthModal L5 tidak dirender karena Vue asal menyerahkan alur itu ke pemanggil; state authorize hanya lokal inert.
// ponytail: PAT asal mengirim token ke API — dibuat disabled no-op di mode statis; handler tidak mengirim token dan tidak menampilkan sukses palsu.
#[component]
pub fn GitLabAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
    /// Nama provider dari `providerInfo` Vue — diterima untuk kompatibilitas API, tidak mengubah judul statis asal.
    #[prop(optional, into)]
    provider_info_name: Option<String>,
) -> impl IntoView {
    let _ = (on_success, provider_info_name);
    let (mode, set_mode) = signal(Option::<GitLabMode>::None);
    let (base_url, set_base_url) = signal(GITLAB_COM.to_string());
    let (client_id, set_client_id) = signal(String::new());
    let (client_secret, set_client_secret) = signal(String::new());
    let (pat, set_pat) = signal(String::new());
    let (error, set_error) = signal(Option::<String>::None);

    let close_reset = on_close;
    let authorize_click = Callback::new(move |_| {
        if client_id.get_untracked().trim().is_empty() {
            set_error.set(Some("Client ID is required".to_string()));
        } else {
            set_error.set(None);
        }
    });
    let pat_click = Callback::new(move |_| {
        if pat.get_untracked().trim().is_empty() {
            set_error.set(Some("Personal Access Token is required".to_string()));
        } else {
            set_error.set(None);
        }
    });

    view! {
        <Modal
            open=open
            title="Connect GitLab Duo".to_string()
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                set_mode.set(None);
                set_base_url.set(GITLAB_COM.to_string());
                set_client_id.set(String::new());
                set_client_secret.set(String::new());
                set_pat.set(String::new());
                set_error.set(None);
                handle_close(&close_reset);
            })
        >
            <div class="flex flex-col gap-4">
                {move || {
                    mode.get().is_none().then(|| view! {
                        <>
                            <p class="text-sm text-text-muted">"Choose how to authenticate with GitLab Duo:"</p>
                            <div class="grid grid-cols-2 gap-3">
                                <button
                                    type="button"
                                    class="flex flex-col items-center gap-2 p-4 rounded-lg border border-border hover:border-brand-500 hover:bg-brand-500/5 transition-colors text-left"
                                    on:click=move |_| { set_mode.set(Some(GitLabMode::OAuth)); set_error.set(None); }
                                >
                                    <span class="material-symbols-outlined text-2xl text-primary">"lock_open"</span>
                                    <div>
                                        <p class="text-sm font-medium">"OAuth App"</p>
                                        <p class="text-xs text-text-muted">"Use a GitLab OAuth application"</p>
                                    </div>
                                </button>
                                <button
                                    type="button"
                                    class="flex flex-col items-center gap-2 p-4 rounded-lg border border-border hover:border-brand-500 hover:bg-brand-500/5 transition-colors text-left"
                                    on:click=move |_| { set_mode.set(Some(GitLabMode::Pat)); set_error.set(None); }
                                >
                                    <span class="material-symbols-outlined text-2xl text-primary">"key"</span>
                                    <div>
                                        <p class="text-sm font-medium">"Personal Access Token"</p>
                                        <p class="text-xs text-text-muted">"Use a GitLab PAT with api scope"</p>
                                    </div>
                                </button>
                            </div>
                        </>
                    })
                }}
                {move || {
                    (mode.get() == Some(GitLabMode::OAuth)).then(|| view! {
                        <>
                            <p class="text-xs text-text-muted">
                                "Create an OAuth app at "
                                <a
                                    href=Signal::derive(move || {
                                        let current = base_url.get();
                                        let trimmed = current.trim();
                                        format!("{}/-/profile/applications", if trimmed.is_empty() { GITLAB_COM } else { trimmed })
                                    })
                                    target="_blank"
                                    rel="noreferrer"
                                    class="text-primary underline"
                                >
                                    "GitLab Applications"
                                </a>
                                " with redirect URI "
                                <code class="bg-sidebar px-1 rounded text-xs">{gitlab_redirect_uri()}</code>
                            </p>
                            <Input value=base_url label="GitLab Base URL".to_string() placeholder=GITLAB_COM.to_string() on_input=Callback::new(move |v: String| set_base_url.set(v)) />
                            <Input value=client_id label="Client ID".to_string() placeholder="Your OAuth application client ID".to_string() on_input=Callback::new(move |v: String| set_client_id.set(v)) />
                            <Input value=client_secret label="Client Secret (optional for PKCE)".to_string() placeholder="Leave empty for public PKCE app".to_string() on_input=Callback::new(move |v: String| set_client_secret.set(v)) />
                            {move || error.get().map(|e| view! { <p class="text-sm text-red-500">{e}</p> })}
                            <div class="flex gap-2">
                                // ponytail: Authorize asal menjalankan OAuth PKCE — dibuat disabled no-op di mode statis.
                                <Button full_width=true disabled=true onclick=authorize_click>"Authorize"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_mode.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </>
                    })
                }}
                {move || {
                    (mode.get() == Some(GitLabMode::Pat)).then(|| view! {
                        <>
                            <p class="text-xs text-text-muted">
                                "Create a PAT at "
                                <a
                                    href=Signal::derive(move || {
                                        let current = base_url.get();
                                        let trimmed = current.trim();
                                        format!("{}/-/user_settings/personal_access_tokens", if trimmed.is_empty() { GITLAB_COM } else { trimmed })
                                    })
                                    target="_blank"
                                    rel="noreferrer"
                                    class="text-primary underline"
                                >
                                    "GitLab Access Tokens"
                                </a>
                                " with scopes: "
                                <code class="bg-sidebar px-1 rounded text-xs">"api"</code>
                                ", "
                                <code class="bg-sidebar px-1 rounded text-xs">"read_user"</code>
                                ", and "
                                <code class="bg-sidebar px-1 rounded text-xs">"ai_features"</code>
                                "."
                            </p>
                            <Input value=base_url label="GitLab Base URL".to_string() placeholder=GITLAB_COM.to_string() on_input=Callback::new(move |v: String| set_base_url.set(v)) />
                            <Input value=pat label="Personal Access Token".to_string() placeholder="glpat-xxxxxxxxxxxxxxxxxxxx".to_string() r#type="password".to_string() on_input=Callback::new(move |v: String| set_pat.set(v)) />
                            {move || error.get().map(|e| view! { <p class="text-sm text-red-500">{e}</p> })}
                            <div class="flex gap-2">
                                // ponytail: Connect PAT asal mengirim token ke API — dibuat disabled no-op di mode statis; tidak ada sukses palsu.
                                <Button full_width=true disabled=true onclick=pat_click>"Connect"</Button>
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| { set_mode.set(None); set_error.set(None); })>"Back"</Button>
                            </div>
                        </>
                    })
                }}
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// IFlowCookieModal
// ---------------------------------------------------------------------------

/// Port IFlowCookieModal.vue: modal autentikasi cookie iFlow.
///
/// Props: `open` signal, `on_close`, `on_success` (tidak pernah terpanggil).
// ponytail: Authenticate asal mengirim cookie ke API — dibuat disabled no-op di mode statis; handler tidak mengirim cookie dan tidak menampilkan sukses palsu.
#[component]
pub fn IFlowCookieModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
) -> impl IntoView {
    let _ = on_success;
    let (cookie, set_cookie) = signal(String::new());
    let (error, set_error) = signal(Option::<String>::None);
    let close_reset = on_close;
    let cookie_submit = Callback::new(move |_| {
        if cookie.get_untracked().trim().is_empty() {
            set_error.set(Some("Please paste your cookie".to_string()));
        } else {
            set_error.set(None);
        }
    });

    view! {
        <Modal
            open=open
            title="iFlow Cookie Authentication".to_string()
            on_close=Callback::new(move |_| {
                set_cookie.set(String::new());
                set_error.set(None);
                handle_close(&close_reset);
            })
        >
            <div class="space-y-4">
                <div class="space-y-2">
                    <p class="text-sm text-text-muted">
                        "To get a fresh API key, paste your browser cookie from "
                        <a
                            href="https://platform.iflow.cn"
                            target="_blank"
                            rel="noopener noreferrer"
                            class="text-primary hover:underline"
                        >
                            "platform.iflow.cn"
                        </a>
                    </p>
                    <div class="bg-surface-secondary p-3 rounded-lg text-xs space-y-2">
                        <p class="font-medium text-text-primary">"How to get cookie:"</p>
                        <ol class="list-decimal list-inside space-y-1 text-text-muted">
                            <li>"Open platform.iflow.cn in your browser"</li>
                            <li>"Login to your account"</li>
                            <li>"Open DevTools (F12) → Application/Storage → Cookies"</li>
                            <li>"Copy the entire cookie string (must include BXAuth)"</li>
                            <li>"Paste it below"</li>
                        </ol>
                    </div>
                </div>

                <div class="space-y-2">
                    <label class="block text-sm font-medium text-text-primary" for="iflow-cookie">
                        "Cookie String"
                    </label>
                    <textarea
                        id="iflow-cookie"
                        rows=4
                        placeholder="BXAuth=xxx; ..."
                        class="w-full px-3 py-2 bg-surface-secondary border border-border rounded-lg text-sm text-text-primary placeholder-text-muted focus:outline-none focus:ring-2 focus:ring-primary resize-none"
                        prop:value=move || cookie.get()
                        on:input=move |ev| set_cookie.set(event_target_value(&ev))
                    />
                </div>

                {move || {
                    error.get().map(|e| view! {
                        <div class="p-3 bg-error/10 border border-error/20 rounded-lg">
                            <p class="text-sm text-error">{e}</p>
                        </div>
                    })
                }}

                <div class="flex gap-3 pt-2">
                    <Button variant=ButtonVariant::Secondary full_width=true onclick=Callback::new(move |_| {
                        set_cookie.set(String::new());
                        set_error.set(None);
                        handle_close(&close_reset);
                    })>"Cancel"</Button>
                    // ponytail: Authenticate asal mengirim cookie ke API — dibuat disabled no-op di mode statis; tidak ada sukses palsu.
                    <Button full_width=true disabled=true onclick=cookie_submit>"Authenticate"</Button>
                </div>
            </div>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// XiaomiMimoAuthModal
// ---------------------------------------------------------------------------

/// Cluster akun Xiaomi MiMo untuk daftar preview (setara `previewClusters` Vue).
#[derive(Clone, Copy, Debug)]
pub struct XiaomiClusterPreview {
    pub id: &'static str,
    pub flag: &'static str,
    pub name: &'static str,
    pub host: &'static str,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub const XIAOMI_CLUSTER_PREVIEW: &[XiaomiClusterPreview] = &[
    XiaomiClusterPreview {
        id: "cn",
        flag: "🇨🇳",
        name: "China (Mainland)",
        host: "mimo-server-cn",
    },
    XiaomiClusterPreview {
        id: "sgp",
        flag: "🇸🇬",
        name: "Singapore",
        host: "mimo-server-sgp",
    },
    XiaomiClusterPreview {
        id: "ams",
        flag: "🇪🇺",
        name: "Europe · Amsterdam",
        host: "mimo-server-ams",
    },
    XiaomiClusterPreview {
        id: "ru",
        flag: "🇷🇺",
        name: "Russia",
        host: "mimo-server-ru",
    },
    XiaomiClusterPreview {
        id: "in",
        flag: "🇮🇳",
        name: "India",
        host: "mimo-server-in",
    },
];

/// Hasil deteksi kredensial desktop lokal (setara `detectResult` Vue).
#[derive(Clone, Debug, Default)]
pub struct XiaomiDetectPreview {
    pub uid: String,
    pub source: String,
    pub has_api_key: bool,
}

/// Koneksi yang sudah ada (setara `existingConnection` Vue).
#[derive(Clone, Debug, Default)]
pub struct XiaomiExistingPreview {
    pub test_status: String,
}

/// Port XiaomiMimoAuthModal.vue: modal Connect Xiaomi MiMo (detect lokal / browser login per cluster).
///
/// Props: `open` signal, `on_close`, `on_success` (tidak pernah terpanggil),
/// `detect` preview kredensial lokal opsional, `existing` preview koneksi opsional.
/// Tanpa `detect`, fase yang tampil adalah `not-found` seperti keadaan awal Vue.
// ponytail: detect/import lokal dan login browser server-side asal memanggil API, membuka jendela login, dan polling status — semuanya dibuat no-op di mode statis; tidak ada jaringan, tidak ada buka browser, tidak ada polling, tidak ada sukses palsu.
// ponytail: translate() asal = runtime i18n DOM — tidak diporting (identitas untuk sekarang) seperti pola header L4.
#[component]
pub fn XiaomiMimoAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
    #[prop(optional)] detect: Option<XiaomiDetectPreview>,
    #[prop(optional)] existing: Option<XiaomiExistingPreview>,
) -> impl IntoView {
    let _ = on_success;
    let (show_cluster, set_show_cluster) = signal(false);
    let (sess_region, set_sess_region) = signal("cn".to_string());
    let (sess_error, set_sess_error) = signal(Option::<String>::None);

    let browser_card = move |on_choose: Callback<()>| {
        view! {
            <div class="bg-surface p-3 rounded-lg border border-border flex flex-col gap-2">
                <div class="flex items-center justify-between">
                    <div class="flex items-center gap-1.5">
                        <span class="material-symbols-outlined text-primary text-base">"login"</span>
                        <span class="text-xs sm:text-sm font-semibold">"Browser Login"</span>
                        <span class="text-[11px] text-text-muted">"No Desktop required"</span>
                    </div>
                    <span class="text-[11px] text-text-muted">"Weekly quota"</span>
                </div>
                <Button variant=ButtonVariant::Outline size=super::button::ButtonSize::Sm full_width=true onclick=on_choose>"Choose cluster & sign in"</Button>
                {move || sess_error.get().map(|e| view! { <p class="text-[11px] text-red-500">{e}</p> })}
            </div>
        }
    };

    view! {
        <Modal
            open=open
            title="Connect Xiaomi MiMo".to_string()
            size=ModalSize::Lg
            on_close=Callback::new(move |_| {
                set_show_cluster.set(false);
                handle_close(&on_close);
            })
        >
            <div class="flex flex-col gap-3.5">
                {match &detect {
                    Some(found) => {
                        let uid = if found.uid.is_empty() { "—".to_string() } else { found.uid.clone() };
                        let leaf = found.source.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
                        let banner = match &existing {
                            Some(conn) => {
                                let status = if conn.test_status == "active" { "Active" } else { "Untested" };
                                view! {
                                    <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
                                        <div class="flex gap-2.5 items-start">
                                            <span class="material-symbols-outlined text-blue-600 dark:text-blue-400 text-lg mt-0.5">"check_circle"</span>
                                            <div class="text-sm text-blue-800 dark:text-blue-200">
                                                <p class="font-medium">"This account is already connected (no need to import again)"</p>
                                                <p class="text-xs mt-0.5 opacity-80">{format!("UID: {uid} · Status: {status}")}</p>
                                            </div>
                                        </div>
                                    </div>
                                }
                                .into_any()
                            }
                            None => view! {
                                <div class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
                                    <div class="flex gap-2.5 items-start">
                                        <span class="material-symbols-outlined text-green-700 dark:text-green-400 text-lg mt-0.5">"check_circle"</span>
                                        <div class="text-sm text-green-800 dark:text-green-200">
                                            <p class="font-medium">"Xiaomi MiMo Desktop credentials found!"</p>
                                            <p class="text-xs mt-0.5 opacity-80">{format!("UID: {uid} · Source: {leaf}")}</p>
                                        </div>
                                    </div>
                                </div>
                            }
                            .into_any(),
                        };
                        let has_existing = existing.is_some();
                        view! {
                            <div class="flex flex-col gap-3">
                                <div class="flex items-center gap-1.5 text-xs font-semibold text-text-muted px-0.5">
                                    <span class="material-symbols-outlined text-primary text-sm">"desktop_windows"</span>
                                    <span>"Desktop Plan · Local credentials"</span>
                                </div>
                                {banner}
                                <div class="flex gap-2">
                                    // ponytail: Connect lokal asal mengirim kredensial ke API — dibuat disabled no-op di mode statis.
                                    <Button variant=ButtonVariant::Outline full_width=true disabled=true>{if has_existing { "Re-sync local credentials" } else { "Connect with local credentials" }}</Button>
                                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| handle_close(&on_close))>{if has_existing { "Close" } else { "Cancel" }}</Button>
                                </div>
                                <div class="relative my-1">
                                    <div class="absolute inset-0 flex items-center">
                                        <div class="w-full border-t border-border" />
                                    </div>
                                    <div class="relative flex justify-center text-xs text-text-muted">
                                        <span class="bg-surface px-2">"or"</span>
                                    </div>
                                </div>
                                {browser_card(Callback::new(move |_| set_show_cluster.set(true)))}
                            </div>
                        }
                        .into_any()
                    }
                    None => view! {
                        <div class="flex flex-col gap-3">
                            <div class="bg-amber-50 dark:bg-amber-900/20 p-3 rounded-lg border border-amber-200 dark:border-amber-800">
                                <div class="flex gap-2.5 items-start">
                                    <span class="material-symbols-outlined text-amber-700 dark:text-amber-400 text-lg mt-0.5">"info"</span>
                                    <div class="text-sm text-amber-800 dark:text-amber-200">
                                        <p class="font-medium">"No local Desktop credentials found"</p>
                                        <p class="text-xs mt-0.5 opacity-80">"You can still sign in via browser — no Desktop client needed."</p>
                                    </div>
                                </div>
                            </div>
                            {browser_card(Callback::new(move |_| set_show_cluster.set(true)))}
                            <div class="mt-1">
                                <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| handle_close(&on_close))>"Cancel"</Button>
                            </div>
                        </div>
                    }
                    .into_any(),
                }}

                {move || {
                    show_cluster.get().then(|| view! {
                        <div class="fixed inset-0 z-[60] flex items-center justify-center p-4 lg-scrim fade-in">
                            <div role="dialog" aria-modal="true" aria-label="Select account cluster" tabindex="-1" class="relative w-full max-w-sm lg-glass-strong rounded-[28px] p-5 flex flex-col gap-3.5 lg-materialize">
                                <div class="flex items-center justify-between">
                                    <div class="flex items-center gap-2">
                                        <span class="material-symbols-outlined text-primary text-lg">"public"</span>
                                        <h3 class="text-sm font-semibold">"Select account cluster"</h3>
                                    </div>
                                    <button
                                        type="button"
                                        aria-label="Close cluster selection"
                                        class="text-text-muted hover:text-text-primary p-2 rounded-full transition-colors cursor-pointer"
                                        on:click=move |_| set_show_cluster.set(false)
                                    >
                                        <span class="material-symbols-outlined text-lg">"close"</span>
                                    </button>
                                </div>
                                <p class="text-xs text-text-muted">"Choose the region cluster of your Xiaomi account:"</p>
                                <div class="flex flex-col gap-2">
                                    {XIAOMI_CLUSTER_PREVIEW.iter().map(|c| {
                                        let cid = c.id.to_string();
                                        view! {
                                            // ponytail: pilih cluster asal memulai login server-side + membuka browser — dibuat disabled no-op di mode statis; daftar cluster dari preview lokal.
                                            <button
                                                type="button"
                                                disabled=true
                                                class="p-3 rounded-lg border border-border text-left flex items-start gap-3 opacity-60 cursor-not-allowed"
                                                on:click=move |_| {
                                                    set_sess_region.set(cid.clone());
                                                    set_sess_error.set(None);
                                                }
                                            >
                                                <span class="text-2xl mt-0.5">{c.flag}</span>
                                                <div class="flex-1 min-w-0">
                                                    <div class="text-sm font-semibold">{c.name}</div>
                                                    <div class="text-xs text-text-muted mt-0.5">{c.host}</div>
                                                </div>
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                                <Button variant=ButtonVariant::Ghost size=super::button::ButtonSize::Sm full_width=true onclick=Callback::new(move |_| set_show_cluster.set(false))>"Cancel"</Button>
                            </div>
                        </div>
                    })
                }}
            </div>
            <span class="hidden">{move || sess_region.get()}</span>
        </Modal>
    }
}

// ---------------------------------------------------------------------------
// ZedAuthModal
// ---------------------------------------------------------------------------

/// Fase ZedAuthModal (setara `phase` Vue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZedPhase {
    Booting,
    Importing,
    IdeFound,
    Success,
    Browser,
    Error,
}

/// Sesi IDE Zed preview (setara `ideSession` Vue).
#[derive(Clone, Debug, Default)]
pub struct ZedIdeSessionPreview {
    pub user_id: String,
    pub access_token: String,
}

/// Data auth browser preview (setara `authData` Vue).
#[derive(Clone, Debug, Default)]
pub struct ZedAuthDataPreview {
    pub auth_url: String,
}

/// Port ZedAuthModal.vue: modal Connect Zed (auto-import IDE / popup OAuth / paste callback).
///
/// Props: `open` signal, `provider_name` (setara `providerInfo.name`, default "Zed"),
/// `on_close`, `on_success` (tidak pernah terpanggil), `phase` preview,
/// `ide_session` preview, `auth_data` preview.
// ponytail: auto-import, browser OAuth via proxy lokal, polling status, dan import/exchange sesi asal semuanya memanggil API/membuka popup — dibuat no-op di mode statis; tidak ada jaringan, tidak ada polling, tidak ada buka browser, tidak ada sukses palsu.
#[component]
pub fn ZedAuthModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional, into)] provider_name: Option<String>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_success: Option<Callback<()>>,
    #[prop(default = ZedPhase::Browser)] phase: ZedPhase,
    #[prop(optional)] ide_session: Option<ZedIdeSessionPreview>,
    #[prop(optional)] auth_data: Option<ZedAuthDataPreview>,
) -> impl IntoView {
    let _ = on_success;
    let (callback_url, set_callback_url) = signal(String::new());
    let (error, set_error) = signal(Option::<String>::None);
    let copied = RwSignal::new(Option::<String>::None);
    let title = format!(
        "Connect {}",
        provider_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("Zed")
    );
    let show_browser_ui = matches!(
        phase,
        ZedPhase::Browser | ZedPhase::Error | ZedPhase::IdeFound
    );
    let auth_url = auth_data
        .as_ref()
        .map(|d| d.auth_url.clone())
        .unwrap_or_default();
    let busy = false;

    let manual_click = Callback::new(move |_| {
        if !callback_url.get_untracked().trim().is_empty() {
            set_error.set(None);
        }
    });

    view! {
        <Modal
            open=open
            title=title
            size=ModalSize::Lg
            on_close=Callback::new(move |_| handle_close(&on_close))
        >
            <div class="flex flex-col gap-4">
                {matches!(phase, ZedPhase::Booting | ZedPhase::Importing).then(|| view! {
                    <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
                        <span class="material-symbols-outlined text-base text-primary animate-spin">"progress_activity"</span>
                        <span class="text-sm">
                            {if phase == ZedPhase::Importing { "Importing session from Zed IDE…" } else { "Detecting Zed IDE session…" }}
                        </span>
                    </div>
                })}

                {(phase == ZedPhase::IdeFound).then(|| {
                    ide_session.clone().map(|s| view! {
                        <div class="space-y-3">
                            <div class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
                                <div class="flex gap-2">
                                    <span class="material-symbols-outlined text-green-600 dark:text-green-400">"check_circle"</span>
                                    <p class="text-sm text-green-800 dark:text-green-200">
                                        {format!("Zed IDE session detected (user {}). Import failed — retry or use browser sign-in below.", s.user_id)}
                                    </p>
                                </div>
                            </div>
                            // ponytail: Import dari Zed IDE asal mengirim sesi ke API — dibuat disabled no-op di mode statis.
                            <Button full_width=true disabled=true>{if busy { "Importing…" } else { "Import from Zed IDE" }}</Button>
                        </div>
                    })
                })}

                {(phase == ZedPhase::Success).then(|| view! {
                    <div class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800 text-sm text-green-800 dark:text-green-200">
                        "Connected successfully."
                    </div>
                })}

                {show_browser_ui.then(|| view! {
                    <>
                        <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
                            <span class="material-symbols-outlined text-base text-primary animate-spin">"progress_activity"</span>
                            <span class="text-sm">"Waiting for popup authorization…"</span>
                        </div>

                        <div class="flex items-center gap-3 my-1">
                            <div class="flex-1 h-px bg-border" />
                            <span class="text-xs text-text-muted uppercase tracking-wider">"Or paste callback URL manually"</span>
                            <div class="flex-1 h-px bg-border" />
                        </div>

                        <div class="space-y-4">
                            <div>
                                <p class="text-sm font-medium mb-2">"Step 1: Open this URL in your browser"</p>
                                <div class="flex gap-2">
                                    <Input
                                        value=Signal::derive({ let u = auth_url.clone(); move || u.clone() })
                                        class="flex-1 font-mono text-xs".to_string()
                                        input_class="font-mono text-xs".to_string()
                                    />
                                    // ponytail: Copy authUrl saja (state lokal, tanpa jaringan); authUrl kosong di mode statis sehingga tombol disabled.
                                    <Button
                                        variant=ButtonVariant::Secondary
                                        icon="content_copy".to_string()
                                        disabled=auth_url.is_empty()
                                        onclick=Callback::new({ let u = auth_url.clone(); let rw = copied; move |_| copy_local(&u, rw, "auth_url") })
                                    >
                                        "Copy"
                                    </Button>
                                </div>
                            </div>

                            <div>
                                <p class="text-sm font-medium mb-2">"Step 2: Paste the callback URL here"</p>
                                <p class="text-xs text-text-muted mb-2">
                                    "After authorization, copy the full URL from your browser (or the local callback page)."
                                </p>
                                <Input
                                    value=callback_url
                                    placeholder="http://127.0.0.1:.../?user_id=...&access_token=...".to_string()
                                    input_class="font-mono text-xs".to_string()
                                    on_input=Callback::new(move |v: String| set_callback_url.set(v))
                                />
                            </div>
                        </div>

                        {move || {
                            error.get().map(|e| view! {
                                <div class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
                                    <p class="text-sm text-red-600 dark:text-red-400">{e}</p>
                                </div>
                            })
                        }}

                        <div class="flex gap-2">
                            // ponytail: Connect asal menukar callback URL ke API — dibuat disabled no-op di mode statis; tidak ada sukses palsu.
                            <Button full_width=true disabled=true onclick=manual_click>{if busy { "Connecting…" } else { "Connect" }}</Button>
                            <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(move |_| handle_close(&on_close))>"Cancel"</Button>
                        </div>
                    </>
                })}
            </div>
        </Modal>
    }
}
