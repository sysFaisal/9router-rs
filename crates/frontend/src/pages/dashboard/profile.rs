//! Port statis 1:1 dari `profile/page.vue`.
//!
//! ponytail: observability/proxy/sticky kini PUT nyata dengan rollback/abaikan gagal; fallback_rr/combo_rr tetap lokal.
//! Language picker hanya state lokal (i18n runtime belum terport); upload file
//! IdP/cert/import hanya membuka modal konfirmasi lokal, isi file tidak dibaca/
//! disimpan. Kredensial (password/client secret) hanya state lokal, tidak disimpan.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{BadgeVariant, Btn, BtnVariant, Card, ConfirmModal, Modal, ModalSize, Pad, TextInput, ToggleBtn};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const LOCALES: &[(&str, &str, &str)] = &[
    ("en", "🇺🇸", "English"), ("vi", "🇻🇳", "Tiếng Việt"), ("zh-CN", "🇨🇳", "简体中文"), ("zh-TW", "🇹🇼", "繁體中文"),
    ("ja", "🇯🇵", "日本語"), ("pt-BR", "🇧🇷", "Português (Brasil)"), ("pt-PT", "🇵🇹", "Português (Portugal)"),
    ("ko", "🇰🇷", "한국어"), ("es", "🇪🇸", "Español"), ("de", "🇩🇪", "Deutsch"), ("fr", "🇫🇷", "Français"),
    ("he", "🇮🇱", "עברית"), ("ar", "🇸🇦", "العربية"), ("ru", "🇷🇺", "Русский"), ("pl", "🇵🇱", "Polski"),
    ("cs", "🇨🇿", "Čeština"), ("nl", "🇳🇱", "Nederlands"), ("tr", "🇹🇷", "Türkçe"), ("uk", "🇺🇦", "Українська"),
    ("tl", "🇵🇭", "Tagalog"), ("id", "🇮🇩", "Indonesia"), ("th", "🇹🇭", "ไทย"), ("km", "🇰🇭", "ខ្មែរ"),
    ("hi", "🇮🇳", "हिन्दी"), ("bn", "🇧🇩", "বাংলা"), ("ur", "🇵🇰", "اردو"), ("ro", "🇷🇴", "Română"),
    ("sv", "🇸🇪", "Svenska"), ("it", "🇮🇹", "Italiano"), ("el", "🇬🇷", "Ελληνικά"), ("hu", "🇭🇺", "Magyar"),
    ("fi", "🇫🇮", "Suomi"), ("da", "🇩🇰", "Dansk"), ("no", "🇳🇴", "Norsk"), ("fa", "🇮🇷", "فارسی"),
];

fn locale_flag(code: &str) -> &'static str {
    LOCALES.iter().find(|(c, _, _)| *c == code).map(|(_, f, _)| *f).unwrap_or("🌐")
}

#[component]
pub fn ProfilePage() -> impl IntoView {
    // ponytail: tema hanya state lokal slice statis; i18n/theme runtime belum terport.
    let (theme, set_theme) = signal("light".to_string());
    let (locale, set_locale) = signal("en".to_string());
    let (lang_open, set_lang_open) = signal(false);
    let (shutdown_open, set_shutdown_open) = signal(false);
    let (oidc_expanded, set_oidc_expanded) = signal(false);
    let (sso_tab, set_sso_tab) = signal("saml".to_string());
    let (auth_mode, set_auth_mode) = signal("password".to_string());
    let (show_guide, set_show_guide) = signal(false);

    // ponytail: static preview settings; ganti dengan respons API asal saat endpoint area ini terport.
    let (require_login, set_require_login) = signal(true);
    let has_password = true;
    let (fallback_rr, set_fallback_rr) = signal(false);
    let (sticky_limit, set_sticky_limit) = signal("3".to_string());
    let (combo_rr, set_combo_rr) = signal(false);
    let (combo_sticky, set_combo_sticky) = signal("1".to_string());
    let (observability, set_observability) = signal(false);
    let (proxy_enabled, set_proxy_enabled) = signal(false);
    let (proxy_url, set_proxy_url) = signal(String::new());
    let (no_proxy, set_no_proxy) = signal(String::new());
    let (proxy_error, set_proxy_error) = signal(String::new());
    let proxy_applying = RwSignal::new(false);

    // ponytail: kredensial hanya state lokal; tidak disimpan/dikirim ke mana pun.
    let (cur_pass, set_cur_pass) = signal(String::new());
    let (new_pass, set_new_pass) = signal(String::new());
    let (confirm_pass, set_confirm_pass) = signal(String::new());
    let (pass_error, set_pass_error) = signal(String::new());
    let (db_auth_open, set_db_auth_open) = signal(false);
    let (db_mode, set_db_mode) = signal("export".to_string());
    let (db_pass, set_db_pass) = signal(String::new());
    let copied = RwSignal::new(None::<String>);

    // SSO forms — lokal saja.
    let (saml_entry, set_saml_entry) = signal(String::new());
    let (saml_issuer, set_saml_issuer) = signal("urn:9router:sp".to_string());
    let (saml_cert, set_saml_cert) = signal(String::new());
    let (saml_label, set_saml_label) = signal("Sign in with SAML SSO".to_string());
    let (saml_email_attr, set_saml_email_attr) = signal("email".to_string());
    let (saml_name_attr, set_saml_name_attr) = signal("name".to_string());
    let (oidc_issuer, set_oidc_issuer) = signal(String::new());
    let (oidc_client_id, set_oidc_client_id) = signal(String::new());
    let (oidc_secret, set_oidc_secret) = signal(String::new());
    let (oidc_scopes, set_oidc_scopes) = signal("openid profile email".to_string());
    let (oidc_label, set_oidc_label) = signal("Sign in with OIDC".to_string());

    // ponytail: settings nyata terbaca per field; gagal request semua preview lama; oidcClientSecret/samlCert tak pernah diisi ke DOM.
    let settings_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if settings_fired.get_untracked() {
            return;
        }
        settings_fired.set(true);
        leptos::task::spawn_local(async move {
            if let Ok(v) = crate::api::get_json("/api/settings").await {
                if !v.is_object() {
                    return;
                }
                let set_bool = |field: &str, setter: WriteSignal<bool>| {
                    if let Some(b) = v.get(field).and_then(serde_json::Value::as_bool) {
                        setter.set(b);
                    }
                };
                let set_text = |field: &str, setter: WriteSignal<String>| {
                    if let Some(s) = v.get(field).and_then(serde_json::Value::as_str) {
                        setter.set(s.to_string());
                    }
                };
                set_bool("requireLogin", set_require_login);
                set_text("authMode", set_auth_mode);
                if let Some(n) = v
                    .get("stickyRoundRobinLimit")
                    .and_then(serde_json::Value::as_i64)
                {
                    set_sticky_limit.set(n.to_string());
                }
                if let Some(n) = v
                    .get("comboStickyRoundRobinLimit")
                    .and_then(serde_json::Value::as_i64)
                {
                    set_combo_sticky.set(n.to_string());
                }
                set_bool("enableObservability", set_observability);
                set_bool("outboundProxyEnabled", set_proxy_enabled);
                set_text("outboundProxyUrl", set_proxy_url);
                set_text("outboundNoProxy", set_no_proxy);
                set_text("samlEntryPoint", set_saml_entry);
                set_text("samlLoginLabel", set_saml_label);
                set_text("samlAttributeEmail", set_saml_email_attr);
                set_text("samlAttributeName", set_saml_name_attr);
                set_text("oidcIssuerUrl", set_oidc_issuer);
                set_text("oidcClientId", set_oidc_client_id);
                set_text("oidcScopes", set_oidc_scopes);
                set_text("oidcLoginLabel", set_oidc_label);
            }
        });
    });

    // ponytail: URL callback statis setara asal (origin tidak dibaca).
    let oidc_redirect = "/api/auth/oidc/callback";
    let saml_acs = "/api/auth/saml/acs";
    let saml_metadata = "/api/auth/saml/metadata";

    // ponytail: semua handler server no-op visual di slice statis.
    let noop = Callback::<()>::new(move |_| {});

    let on_password_submit = move |_| {
        if new_pass.get() != confirm_pass.get() {
            set_pass_error.set("Passwords do not match".to_string());
        } else {
            set_pass_error.set(String::new());
            // ponytail: update password non-operasional.
        }
    };

    let theme_btn = move |opt: &'static str, icon: &'static str| {
        view! {
            <button type="button" aria-pressed=move || theme.get() == opt
                class=move || format!("flex items-center justify-center gap-1 sm:gap-1.5 px-2 sm:px-3 py-1.5 rounded-full font-medium transition-all flex-1 sm:flex-initial {}", if theme.get() == opt { "bg-[#e56a4a] text-white shadow-sm" } else { "text-text-muted hover:text-text-main" })
                on:click={let o = opt.to_string(); move |_| set_theme.set(o.clone())}>
                <span class="material-symbols-outlined text-[18px]">{icon}</span>
                <span class="capitalize text-xs sm:text-sm">{opt}</span>
            </button>
        }
    };

    view! {
        <div class="max-w-2xl mx-auto px-4 sm:px-0">
            <div class="flex flex-col gap-6">
                <Card pad=Pad::Md>
                    <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4 mb-4">
                        <div class="flex items-center gap-3 sm:gap-4">
                            <div class="size-10 sm:size-12 rounded-lg bg-green-500/10 text-green-500 flex items-center justify-center shrink-0">
                                <span class="material-symbols-outlined text-xl sm:text-2xl">"computer"</span>
                            </div>
                            <div>
                                <h2 class="text-lg sm:text-xl font-semibold">"Local Mode"</h2>
                                <p class="text-sm text-text-muted">"Running on your machine"</p>
                            </div>
                        </div>
                        <div class="inline-flex p-1 rounded-full lg-inset w-full sm:w-auto">
                            {theme_btn("light", "light_mode")}
                            {theme_btn("dark", "dark_mode")}
                            {theme_btn("system", "contrast")}
                        </div>
                    </div>
                    <div class="flex flex-col gap-3 pt-4 border-t border-border">
                        <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between p-3 rounded-lg bg-bg border border-border gap-2">
                            <div>
                                <p class="font-medium text-sm sm:text-base">"Database Location"</p>
                                <p class="text-xs sm:text-sm text-text-muted font-mono break-all">"~/.9router/db/data.sqlite"</p>
                            </div>
                        </div>
                        <div class="flex flex-col sm:flex-row gap-2">
                            <Btn variant=BtnVariant::Secondary icon="download".to_string() class="w-full sm:w-auto"
                                on_click=Callback::new(move |_| { set_db_mode.set("export".to_string()); set_db_pass.set(String::new()); set_db_auth_open.set(true); })>
                                "Download Backup"
                            </Btn>
                            <Btn variant=BtnVariant::Outline icon="upload".to_string() class="w-full sm:w-auto"
                                on_click=Callback::new(move |_| { set_db_mode.set("import".to_string()); set_db_pass.set(String::new()); set_db_auth_open.set(true); })>
                                "Import Backup"
                            </Btn>
                            <input type="file" accept="application/json,.json" class="hidden" />
                        </div>
                    </div>
                </Card>

                <Card pad=Pad::Md>
                    <div class="flex items-center gap-3 mb-4">
                        <div class="size-10 rounded-lg bg-blue-500/10 text-blue-500 flex items-center justify-center shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"language"</span>
                        </div>
                        <h3 class="text-base sm:text-lg font-semibold">"Language"</h3>
                    </div>
                    <button type="button" data-i18n-skip="true" class="flex items-center justify-between w-full p-3 rounded-lg bg-bg border border-border hover:border-brand-500/50 transition-colors"
                        on:click=move |_| set_lang_open.set(true)>
                        <span class="text-sm text-text-muted">"Display language"</span>
                        <span class="text-2xl">{move || locale_flag(&locale.get())}</span>
                    </button>
                </Card>

                <Card pad=Pad::Md>
                    <div class="flex items-center gap-3 mb-4">
                        <div class="p-2 rounded-lg bg-brand-500/10 text-primary shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"shield"</span>
                        </div>
                        <h3 class="text-base sm:text-lg font-semibold">"Security"</h3>
                    </div>
                    <div class="flex flex-col gap-4">
                        <div class="flex items-start sm:items-center justify-between gap-4">
                            <div class="flex-1 min-w-0">
                                <p class="font-medium text-sm sm:text-base">"Require login"</p>
                                <p class="text-xs sm:text-sm text-text-muted">"When ON, dashboard requires password. When OFF, access without login."</p>
                            </div>
                            <ToggleBtn checked=require_login on_change=Callback::new(move |v: bool| {
                                let old = require_login.get_untracked();
                                set_require_login.set(v);
                                leptos::task::spawn_local(async move {
                                    if crate::api::post_json(
                                        "/api/settings/require-login",
                                        &serde_json::json!({"requireLogin": v}),
                                    )
                                    .await
                                    .is_err()
                                    {
                                        set_require_login.set(old);
                                    }
                                });
                            }) />
                        </div>
                        {move || if require_login.get() {
                            Some(view! {
                                <div class="flex flex-col gap-4 pt-4 border-t border-border/50">
                                    {if has_password {
                                        Some(view! {
                                            <div class="flex flex-col gap-2">
                                                <label class="text-xs sm:text-sm font-medium">"Current Password"</label>
                                                <TextInput value=cur_pass input_type="password".to_string() placeholder="Enter current password".to_string() required=true
                                                    on_input=Callback::new(move |v: String| set_cur_pass.set(v)) />
                                            </div>
                                        })
                                    } else { None }}
                                    <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
                                        <div class="flex flex-col gap-2">
                                            <label class="text-xs sm:text-sm font-medium">"New Password"</label>
                                            <TextInput value=new_pass input_type="password".to_string() placeholder="Enter new password".to_string() required=true
                                                on_input=Callback::new(move |v: String| set_new_pass.set(v)) />
                                        </div>
                                        <div class="flex flex-col gap-2">
                                            <label class="text-xs sm:text-sm font-medium">"Confirm New Password"</label>
                                            <TextInput value=confirm_pass input_type="password".to_string() placeholder="Confirm new password".to_string() required=true
                                                on_input=Callback::new(move |v: String| set_confirm_pass.set(v)) />
                                        </div>
                                    </div>
                                    {move || if !pass_error.get().is_empty() {
                                        Some(view! { <p class="text-xs sm:text-sm text-red-500">{move || pass_error.get()}</p> })
                                    } else { None }}
                                    <div class="pt-2">
                                        <Btn class="w-full sm:w-auto" on_click=Callback::new(on_password_submit)>
                                            {if has_password { "Update Password" } else { "Set Password" }}
                                        </Btn>
                                    </div>
                                </div>
                            }.into_any())
                        } else { None }}
                    </div>
                </Card>

                <Card pad=Pad::Md>
                    <button type="button" class="w-full flex items-center gap-3 text-left" on:click=move |_| set_oidc_expanded.update(|v| *v = !*v)>
                        <div class="p-2 rounded-lg bg-indigo-500/10 text-indigo-500 shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"lock_open"</span>
                        </div>
                        <div class="flex-1 min-w-0">
                            <h3 class="text-base sm:text-lg font-semibold">"Single Sign-On (SSO)"</h3>
                            <p class="text-xs text-text-muted">"Optional SSO via Okta, Entra ID, Keycloak, or OIDC"</p>
                        </div>
                        <span class="material-symbols-outlined text-text-muted shrink-0">{move || if oidc_expanded.get() { "expand_less" } else { "expand_more" }}</span>
                    </button>

                    {move || if oidc_expanded.get() {
                        Some(view! {
                            <div class="flex flex-col gap-4 mt-4">
                                <p class="text-xs sm:text-sm text-text-muted">"Configure enterprise Single Sign-On (SSO) for dashboard access using SAML 2.0 or OIDC."</p>
                                <div class="flex flex-col gap-2">
                                    <label class="font-medium text-sm sm:text-base">"SSO Protocol"</label>
                                    <div class="flex p-1 rounded-full lg-inset">
                                        {["saml", "oidc"].iter().map(|tab| {
                                            let tab_owned = tab.to_string();
                                            let tab_class = tab_owned.clone();
                                            let label = if *tab == "saml" { "SAML 2.0" } else { "OIDC" };
                                            view! {
                                                <button type="button" aria-pressed=move || sso_tab.get() == tab_owned
                                                    class=move || format!("flex-1 py-1.5 px-3 rounded-full font-medium text-xs sm:text-sm transition-all text-center {}", if sso_tab.get() == tab_class { "bg-[#e56a4a] text-white shadow-sm" } else { "text-text-muted hover:text-text-main" })
                                                    on:click={let t = tab.to_string(); move |_| set_sso_tab.set(t.clone())}>
                                                    {label}
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>
                                <div class="flex flex-col gap-2">
                                    <label class="font-medium text-sm sm:text-base">"Auth Mode"</label>
                                    <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
                                        {[
                                            ("password", "Password only", "Keep legacy password login."),
                                            ("sso", "SSO only", "Require SSO for dashboard access."),
                                            ("both", "Both", "Allow password or SSO login."),
                                        ].iter().map(|(val, title, desc)| {
                                            let val_owned = val.to_string();
                                            let title_s = title.to_string();
                                            let desc_s = desc.to_string();
                                            view! {
                                                <button type="button"
                                                    class=move || format!("text-left rounded-lg border p-3 transition-colors {}", if auth_mode.get() == val_owned { "border-brand-500 bg-brand-500/5" } else { "border-border bg-bg hover:bg-black/5 dark:hover:bg-white/5" })
                                                    on:click={let v2 = val.to_string(); move |_| set_auth_mode.set(v2.clone())}>
                                                    <p class="font-medium text-sm sm:text-base">{title_s}</p>
                                                    <p class="text-xs sm:text-sm text-text-muted mt-1">{desc_s}</p>
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>

                                {move || if sso_tab.get() == "saml" {
                                    Some(view! {
                                        <div class="flex flex-col gap-4 pt-2 border-t border-border/50">
                                            <div class="rounded-lg border border-border bg-bg/80 overflow-hidden">
                                                <button type="button" class="w-full p-3 flex items-center justify-between gap-2 text-left hover:bg-surface/50 transition-colors" on:click=move |_| set_show_guide.update(|v| *v = !*v)>
                                                    <div class="flex items-center gap-2">
                                                        <span class="material-symbols-outlined text-primary text-lg">"menu_book"</span>
                                                        <div>
                                                            <p class="font-semibold text-xs sm:text-sm text-text-main">"IdP Setup Guidelines & Provider Configuration Instructions"</p>
                                                            <p class="text-[11px] text-text-muted">"Click to view setup steps for AWS IAM Identity Center, Okta, Entra ID, Keycloak, & Authentik"</p>
                                                        </div>
                                                    </div>
                                                    <span class="material-symbols-outlined text-text-muted transition-transform text-lg" style=move || if show_guide.get() { "transform: rotate(180deg)" } else { "transform: none" }>"expand_more"</span>
                                                </button>
                                                {move || if show_guide.get() {
                                                    Some(view! {
                                                        <div class="p-4 border-t border-border bg-surface/30 text-xs text-text-main flex flex-col gap-3">
                                                            <div class="p-2.5 rounded border border-brand-500/20 bg-brand-500/5 text-primary text-xs">
                                                                <p class="font-semibold mb-1">"🔑 Required Service Provider (SP) Values for your IdP Setup:"</p>
                                                                <ul class="list-disc pl-4 space-y-1 font-mono text-[11px]">
                                                                    <li><b>"Assertion Consumer Service (ACS) URL:"</b> <code class="bg-bg px-1 py-0.5 rounded break-all">{saml_acs}</code></li>
                                                                    <li><b>"SP Entity ID / Audience URI:"</b> <code class="bg-bg px-1 py-0.5 rounded break-all">{move || saml_issuer.get()}</code></li>
                                                                    <li><b>"NameID Format:"</b> <code class="bg-bg px-1 py-0.5 rounded">"EmailAddress"</code></li>
                                                                </ul>
                                                            </div>
                                                            <div class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
                                                                <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                                                                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>"☁️"</span>" AWS IAM Identity Center"</p>
                                                                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                                                                        <li>"Applications → " <b>"Add application"</b> " → Select " <b>"Add custom SAML 2.0 application"</b> "."</li>
                                                                        <li>"Set " <b>"Application ACS URL"</b> " to " <code class="text-text-main font-mono">{saml_acs}</code> "."</li>
                                                                        <li>"Set " <b>"Application SAML audience"</b> " to " <code class="text-text-main font-mono">{move || saml_issuer.get()}</code> "."</li>
                                                                    </ol>
                                                                </div>
                                                                <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                                                                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>"🔷"</span>" Microsoft Entra ID (Azure AD)"</p>
                                                                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                                                                        <li>"Enterprise Applications → " <b>"New application"</b> " → " <b>"Create your own application"</b> "."</li>
                                                                        <li>"Select " <b>"Single sign-on"</b> " → " <b>"SAML"</b> "."</li>
                                                                    </ol>
                                                                </div>
                                                                <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                                                                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>"🟢"</span>" Okta / Auth0"</p>
                                                                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                                                                        <li>"Applications → " <b>"Create App Integration"</b> " → Select " <b>"SAML 2.0"</b> "."</li>
                                                                        <li>"Single Sign-On URL:" <code class="text-text-main font-mono">{saml_acs}</code></li>
                                                                    </ol>
                                                                </div>
                                                                <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                                                                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>"🛡️"</span>" Keycloak / Authentik"</p>
                                                                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                                                                        <li>"Clients → " <b>"Create client"</b> " → Select " <b>"SAML"</b> "."</li>
                                                                        <li><b>"Client ID:"</b> <code class="text-text-main font-mono">{move || saml_issuer.get()}</code></li>
                                                                    </ol>
                                                                </div>
                                                            </div>
                                                        </div>
                                                    }.into_any())
                                                } else { None }}
                                            </div>

                                            <div class="p-3 rounded-lg border border-dashed border-brand-500/40 bg-brand-500/5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                                                <div>
                                                    <p class="font-medium text-sm text-text-main">"1-Click IdP Metadata XML Import"</p>
                                                    <p class="text-xs text-text-muted">"Auto-fill SSO URL, Issuer & Cert from XML metadata"</p>
                                                </div>
                                                <Btn variant=BtnVariant::Outline size=super::BtnSize::Sm icon="upload_file".to_string() disabled=true>"Upload Metadata XML"</Btn>
                                                <input type="file" accept=".xml,application/xml,text/xml" class="hidden" />
                                            </div>

                                            <div class="grid grid-cols-1 gap-4">
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Single Sign-On Service URL (samlEntryPoint)"</label>
                                                    <TextInput value=saml_entry placeholder="https://idp.example.com/app/saml/sso/...".to_string()
                                                        on_input=Callback::new(move |v: String| set_saml_entry.set(v)) />
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"SP Entity ID / Audience (samlIssuer)"</label>
                                                    <TextInput value=saml_issuer placeholder="urn:9router:sp".to_string()
                                                        on_input=Callback::new(move |v: String| set_saml_issuer.set(v)) />
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <div class="flex items-center justify-between">
                                                        <label class="font-medium text-sm sm:text-base">"IdP X.509 Certificate (samlCert)"</label>
                                                        <Btn variant=BtnVariant::Outline size=super::BtnSize::Sm icon="file_upload".to_string() disabled=true>"Upload Certificate"</Btn>
                                                        <input type="file" accept=".crt,.pem,.cer,text/plain" class="hidden" />
                                                    </div>
                                                    <textarea rows="4" placeholder="-----BEGIN CERTIFICATE-----\nMIIC...\n-----END CERTIFICATE-----"
                                                        class="w-full p-2.5 rounded-lg border border-border bg-bg text-xs font-mono text-text-main focus:outline-none focus:border-primary"
                                                        prop:value=move || saml_cert.get()
                                                        on:input=move |ev| set_saml_cert.set(event_target_value(&ev)) />
                                                    <p class="text-xs text-text-muted">"Paste raw Base64 certificate or PEM block."</p>
                                                </div>
                                                <div class="grid grid-cols-1 sm:grid-cols-3 gap-4">
                                                    <div class="flex flex-col gap-2">
                                                        <label class="font-medium text-sm sm:text-base">"Login Button Label"</label>
                                                        <TextInput value=saml_label placeholder="Sign in with SAML SSO".to_string()
                                                            on_input=Callback::new(move |v: String| set_saml_label.set(v)) />
                                                    </div>
                                                    <div class="flex flex-col gap-2">
                                                        <label class="font-medium text-sm sm:text-base">"Email Claim Attribute"</label>
                                                        <TextInput value=saml_email_attr placeholder="email".to_string()
                                                            on_input=Callback::new(move |v: String| set_saml_email_attr.set(v)) />
                                                    </div>
                                                    <div class="flex flex-col gap-2">
                                                        <label class="font-medium text-sm sm:text-base">"Display Name Claim"</label>
                                                        <TextInput value=saml_name_attr placeholder="name".to_string()
                                                            on_input=Callback::new(move |v: String| set_saml_name_attr.set(v)) />
                                                    </div>
                                                </div>
                                            </div>

                                            <div class="flex flex-col gap-2 p-3 rounded-lg border border-border bg-bg text-xs sm:text-sm text-text-muted">
                                                <div class="flex items-center justify-between gap-2">
                                                    <div>
                                                        <p class="font-medium text-text-main">"ACS Callback URL"</p>
                                                        <code class="block break-all font-mono text-xs">{saml_acs}</code>
                                                    </div>
                                                    <Btn variant=BtnVariant::Outline size=super::BtnSize::Sm icon="content_copy".to_string()
                                                        on_click=Callback::new(move |_| copy_local(saml_acs, copied, "saml-acs"))>"Copy"</Btn>
                                                </div>
                                                <div class="flex items-center justify-between gap-2 pt-2 border-t border-border/50">
                                                    <div>
                                                        <p class="font-medium text-text-main">"SP XML Metadata"</p>
                                                        <code class="block break-all font-mono text-xs">{saml_metadata}</code>
                                                    </div>
                                                    <span class="inline-flex items-center gap-1 text-xs font-medium text-primary">
                                                        <span class="material-symbols-outlined text-[16px]">"download"</span>"Download XML"
                                                    </span>
                                                </div>
                                            </div>

                                            <div class="flex flex-col sm:flex-row gap-2 pt-2 border-t border-border/50">
                                                <Btn class="w-full sm:w-auto" disabled=true on_click=noop>"Save SAML settings"</Btn>
                                                <Btn variant=BtnVariant::Outline class="w-full sm:w-auto" disabled=true on_click=noop>"Test SAML settings"</Btn>
                                            </div>
                                        </div>
                                    }.into_any())
                                } else {
                                    Some(view! {
                                        <div class="flex flex-col gap-4 pt-2 border-t border-border/50">
                                            <div class="grid grid-cols-1 gap-4">
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Issuer URL"</label>
                                                    <TextInput value=oidc_issuer placeholder="https://auth.example.com/application/o/9router/".to_string()
                                                        on_input=Callback::new(move |v: String| set_oidc_issuer.set(v)) />
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Client ID"</label>
                                                    <TextInput value=oidc_client_id placeholder="9router-dashboard".to_string()
                                                        on_input=Callback::new(move |v: String| set_oidc_client_id.set(v)) />
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Client Secret"</label>
                                                    <TextInput value=oidc_secret input_type="password".to_string() placeholder="Leave blank to keep existing secret".to_string()
                                                        on_input=Callback::new(move |v: String| set_oidc_secret.set(v)) />
                                                    <p class="text-xs sm:text-sm text-text-muted">"This value is write-only after saving."</p>
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Scopes"</label>
                                                    <TextInput value=oidc_scopes placeholder="openid profile email".to_string()
                                                        on_input=Callback::new(move |v: String| set_oidc_scopes.set(v)) />
                                                </div>
                                                <div class="flex flex-col gap-2">
                                                    <label class="font-medium text-sm sm:text-base">"Login Button Label"</label>
                                                    <TextInput value=oidc_label placeholder="Sign in with OIDC".to_string()
                                                        on_input=Callback::new(move |v: String| set_oidc_label.set(v)) />
                                                </div>
                                            </div>
                                            <div class="rounded-lg border border-border bg-bg p-3 text-xs sm:text-sm text-text-muted">
                                                <p class="font-medium text-text-main mb-1">"Redirect URI"</p>
                                                <code class="block break-all font-mono">{oidc_redirect}</code>
                                            </div>
                                            <div class="flex flex-col sm:flex-row gap-2 pt-2 border-t border-border/50">
                                                <Btn class="w-full sm:w-auto" disabled=true on_click=noop>"Save OIDC settings"</Btn>
                                                <Btn variant=BtnVariant::Outline class="w-full sm:w-auto" disabled=true on_click=noop>"Test connection"</Btn>
                                            </div>
                                        </div>
                                    }.into_any())
                                }}
                            </div>
                        }.into_any())
                    } else { None }}
                </Card>

                <Card pad=Pad::Md>
                    <div class="flex items-center gap-3 mb-4">
                        <div class="p-2 rounded-lg bg-blue-500/10 text-blue-500 shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"route"</span>
                        </div>
                        <h3 class="text-base sm:text-lg font-semibold">"Routing Strategy"</h3>
                    </div>
                    <div class="flex flex-col gap-4">
                        <div class="flex items-start sm:items-center justify-between gap-4">
                            <div class="flex-1 min-w-0">
                                <p class="font-medium text-sm sm:text-base">"Round Robin"</p>
                                <p class="text-xs sm:text-sm text-text-muted">"Cycle through accounts to distribute load"</p>
                            </div>
                            <ToggleBtn checked=fallback_rr on_change=Callback::new(move |v: bool| {
                                set_fallback_rr.set(v);
                                if v {
                                    if let Ok(n) = sticky_limit.get_untracked().trim().parse::<i64>() {
                                        if n > 0 {
                                            leptos::task::spawn_local(async move {
                                                let _ = crate::api::put_json("/api/settings", &serde_json::json!({"stickyRoundRobinLimit": n})).await;
                                            });
                                        }
                                    }
                                }
                            }) />
                        </div>
                        {move || if fallback_rr.get() {
                            Some(view! {
                                <div class="flex items-start sm:items-center justify-between gap-4 pt-2 border-t border-border/50">
                                    <div class="flex-1 min-w-0">
                                        <p class="font-medium text-sm sm:text-base">"Sticky Limit"</p>
                                        <p class="text-xs sm:text-sm text-text-muted">"Calls per account before switching"</p>
                                    </div>
                                    <TextInput value=sticky_limit input_type="number".to_string() class="w-16 sm:w-20 text-center shrink-0"
                                        on_input=Callback::new(move |v: String| set_sticky_limit.set(v)) />
                                </div>
                            }.into_any())
                        } else { None }}
                        <div class="flex items-start sm:items-center justify-between gap-4 pt-4 border-t border-border/50">
                            <div class="flex-1 min-w-0">
                                <p class="font-medium text-sm sm:text-base">"Combo Round Robin"</p>
                                <p class="text-xs sm:text-sm text-text-muted">"Cycle through providers in combos instead of always starting with first"</p>
                            </div>
                            <ToggleBtn checked=combo_rr on_change=Callback::new(move |v: bool| {
                                set_combo_rr.set(v);
                                if v {
                                    if let Ok(n) = combo_sticky.get_untracked().trim().parse::<i64>() {
                                        if n > 0 {
                                            leptos::task::spawn_local(async move {
                                                let _ = crate::api::put_json("/api/settings", &serde_json::json!({"comboStickyRoundRobinLimit": n})).await;
                                            });
                                        }
                                    }
                                }
                            }) />
                        </div>
                        {move || if combo_rr.get() {
                            Some(view! {
                                <div class="flex items-center justify-between pt-2 border-t border-border/50">
                                    <div>
                                        <p class="font-medium">"Combo Sticky Limit"</p>
                                        <p class="text-sm text-text-muted">"Calls per combo model before switching"</p>
                                    </div>
                                    <TextInput value=combo_sticky input_type="number".to_string() class="w-20 text-center"
                                        on_input=Callback::new(move |v: String| set_combo_sticky.set(v)) />
                                </div>
                            }.into_any())
                        } else { None }}
                        <p class="text-xs text-text-muted italic pt-2 border-t border-border/50">
                            {move || {
                                let a = if fallback_rr.get() {
                                    format!("Currently distributing requests across all available accounts with {} calls per account.", if sticky_limit.get().is_empty() { "3".to_string() } else { sticky_limit.get() })
                                } else {
                                    "Currently using accounts in priority order (Fill First).".to_string()
                                };
                                let b = if combo_rr.get() {
                                    let n = if combo_sticky.get().is_empty() { "1".to_string() } else { combo_sticky.get() };
                                    format!(" Combos rotate after {} call{} per model.", n, if n == "1" { "" } else { "s" })
                                } else {
                                    " Combos always start with their first model.".to_string()
                                };
                                format!("{}{}", a, b)
                            }}
                        </p>
                    </div>
                </Card>

                <Card pad=Pad::Md>
                    <div class="flex items-center gap-3 mb-4">
                        <div class="p-2 rounded-lg bg-purple-500/10 text-purple-500 shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"wifi"</span>
                        </div>
                        <h3 class="text-base sm:text-lg font-semibold">"Network"</h3>
                    </div>
                    <div class="flex flex-col gap-4">
                        <div class="flex items-start sm:items-center justify-between gap-4">
                            <div class="flex-1 min-w-0">
                                <p class="font-medium text-sm sm:text-base">"Outbound Proxy"</p>
                                <p class="text-xs sm:text-sm text-text-muted">"Enable proxy for OAuth + provider outbound requests."</p>
                            </div>
                            <ToggleBtn checked=proxy_enabled on_change=Callback::new(move |v: bool| {
                                let old = proxy_enabled.get_untracked();
                                set_proxy_enabled.set(v);
                                leptos::task::spawn_local(async move {
                                    if crate::api::put_json("/api/settings", &serde_json::json!({"outboundProxyEnabled": v})).await.is_err() {
                                        set_proxy_enabled.set(old);
                                    }
                                });
                            }) />
                        </div>
                        {move || if proxy_enabled.get() {
                            Some(view! {
                                <div class="flex flex-col gap-4 pt-2 border-t border-border/50">
                                    <div class="flex flex-col gap-2">
                                        <label class="font-medium text-sm sm:text-base">"Proxy URL"</label>
                                        <TextInput value=proxy_url placeholder="http://127.0.0.1:7897".to_string()
                                            on_input=Callback::new(move |v: String| set_proxy_url.set(v)) />
                                        <p class="text-xs sm:text-sm text-text-muted">"Leave empty to inherit existing env proxy (if any)."</p>
                                    </div>
                                    <div class="flex flex-col gap-2 pt-2 border-t border-border/50">
                                        <label class="font-medium text-sm sm:text-base">"No Proxy"</label>
                                        <TextInput value=no_proxy placeholder="localhost,127.0.0.1".to_string()
                                            on_input=Callback::new(move |v: String| set_no_proxy.set(v)) />
                                        <p class="text-xs sm:text-sm text-text-muted">"Comma-separated hostnames/domains to bypass the proxy."</p>
                                    </div>
                                    <div class="pt-2 border-t border-border/50 flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
                                        <Btn variant=BtnVariant::Secondary class="w-full sm:w-auto" disabled=true on_click=noop>"Test proxy URL"</Btn>
                                        <Btn class="w-full sm:w-auto" disabled=Signal::derive(move || proxy_applying.get()) on_click=Callback::new(move |_| {
                                            if proxy_applying.get_untracked() {
                                                return;
                                            }
                                            let body = serde_json::json!({
                                                "outboundProxyEnabled": proxy_enabled.get_untracked(),
                                                "outboundProxyUrl": proxy_url.get_untracked(),
                                                "outboundNoProxy": no_proxy.get_untracked(),
                                            });
                                            proxy_applying.set(true);
                                            set_proxy_error.set(String::new());
                                            leptos::task::spawn_local(async move {
                                                let result = crate::api::put_json("/api/settings", &body).await;
                                                proxy_applying.set(false);
                                                if let Err(e) = result {
                                                    let msg = match &e {
                                                        crate::api::ApiError::Network(_) => "Tidak dapat terhubung ke server.".to_string(),
                                                        crate::api::ApiError::Status(_, body) => serde_json::from_str::<serde_json::Value>(body).ok()
                                                            .and_then(|v| v.get("error").and_then(serde_json::Value::as_str).map(|s| s.to_string()))
                                                            .filter(|s| !s.trim().is_empty())
                                                            .unwrap_or_else(|| "Permintaan gagal. Silakan coba lagi.".to_string()),
                                                        _ => e.to_string(),
                                                    };
                                                    set_proxy_error.set(msg);
                                                }
                                            });
                                        })>"Apply"</Btn>
                                    </div>
                                    {move || {
                                        let msg = proxy_error.get();
                                        (!msg.trim().is_empty()).then(|| view! {
                                            <p role="alert" class="text-xs text-red-500">{msg}</p>
                                        })
                                    }}
                                </div>
                            }.into_any())
                        } else { None }}
                    </div>
                </Card>

                <Card pad=Pad::Md>
                    <div class="flex items-center gap-3 mb-4">
                        <div class="p-2 rounded-lg bg-orange-500/10 text-orange-500 shrink-0">
                            <span class="material-symbols-outlined text-[20px]">"monitoring"</span>
                        </div>
                        <h3 class="text-base sm:text-lg font-semibold">"Observability"</h3>
                    </div>
                    <div class="flex items-start sm:items-center justify-between gap-4">
                        <div class="flex-1 min-w-0">
                            <p class="font-medium text-sm sm:text-base">"Enable Observability"</p>
                            <p class="text-xs sm:text-sm text-text-muted">"Record request details for inspection in the logs view"</p>
                        </div>
                        <ToggleBtn checked=observability on_change=Callback::new(move |v: bool| {
                            let old = observability.get_untracked();
                            set_observability.set(v);
                            leptos::task::spawn_local(async move {
                                if crate::api::put_json("/api/settings", &serde_json::json!({"enableObservability": v})).await.is_err() {
                                    set_observability.set(old);
                                }
                            });
                        }) />
                    </div>
                </Card>

                <div class="flex flex-col sm:flex-row gap-2">
                    <Btn variant=BtnVariant::Outline icon="power_settings_new".to_string() class="w-full text-red-500 border-red-200 hover:bg-red-50 hover:border-red-300"
                        on_click=Callback::new(move |_| set_shutdown_open.set(true))>"Shutdown"</Btn>
                    <Btn variant=BtnVariant::Outline icon="logout".to_string() class="w-full" on_click=noop>"Logout"</Btn>
                </div>

                <div class="text-center text-xs sm:text-sm text-text-muted py-4">
                    <p>"9Router Proxy v0.1.0"</p>
                    <p class="mt-1">"Local Mode - All data stored on your machine"</p>
                </div>
            </div>

            <Modal open=lang_open title="Language".to_string() size=ModalSize::Sm on_close=Callback::new(move |_| set_lang_open.set(false))>
                <div class="flex flex-col gap-1 max-h-[60vh] overflow-y-auto">
                    {LOCALES.iter().map(|(code, flag, name)| {
                        let code_owned = code.to_string();
                        view! {
                            <button type="button" class="flex items-center gap-3 rounded-lg px-3 py-2 text-left hover:bg-black/5 dark:hover:bg-white/5"
                                on:click={let c = code.to_string(); move |_| { set_locale.set(c.clone()); set_lang_open.set(false); }}>
                                <span class="text-xl" >{*flag}</span>
                                <span class="text-sm text-text-main flex-1">{*name}</span>
                                {move || if locale.get() == code_owned { Some(view! { <span class="material-symbols-outlined text-primary text-[18px]">"check"</span> }) } else { None }}
                            </button>
                        }
                    }).collect_view()}
                </div>
            </Modal>

            <ConfirmModal open=shutdown_open title="Close Proxy".to_string() message="Are you sure you want to close the proxy server?".to_string()
                confirm_text="Close".to_string() variant=BadgeVariant::Error
                on_close=Callback::new(move |_| set_shutdown_open.set(false)) on_confirm=Callback::new(move |_| set_shutdown_open.set(false)) />

            <Modal open=db_auth_open title="Confirm Password".to_string() size=ModalSize::Sm on_close=Callback::new(move |_| set_db_auth_open.set(false))>
                <p class="text-text-muted mb-3 text-sm">{move || format!("Enter your current password to {} the database.", if db_mode.get() == "export" { "export" } else { "import" })}</p>
                <TextInput value=db_pass input_type="password".to_string() placeholder="Current password".to_string()
                    on_input=Callback::new(move |v: String| set_db_pass.set(v)) />
                <div class="flex items-center justify-end gap-2 pt-4">
                    <Btn variant=BtnVariant::Ghost on_click=Callback::new(move |_| set_db_auth_open.set(false))>"Cancel"</Btn>
                    <Btn disabled=false on_click=Callback::new(move |_| {
                        // ponytail: export/import database non-operasional di slice statis.
                        set_db_auth_open.set(false);
                    })>"Confirm"</Btn>
                </div>
            </Modal>
        </div>
    }
}
