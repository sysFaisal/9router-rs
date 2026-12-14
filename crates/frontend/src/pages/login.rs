// ponytail: login 1:1 dari src/app/login/page.vue, dihubungkan ke /api/auth/*.
// handleSetNewPassword/handleOidcLogin/handleSamlLogin tetap disabled/no-op;
// password hanya signal lokal sesaat untuk POST, tidak disimpan JS.
use leptos::prelude::*;
use leptos_router::hooks::use_navigate;
use serde_json::json;

// ponytail: konstanta preview lokal menggantikan ref asal.
const CARD_CLASS: &str = "lg-surface rounded-[18px] p-6";
const BTN_PRIMARY_CLASS: &str = "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 bg-[#e56a4a] hover:bg-[#c24a2f] text-white disabled:bg-surface-3 disabled:text-text-muted h-9 px-4 text-sm rounded-full w-full";
const BTN_SECONDARY_CLASS: &str = "lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 bg-white/50 hover:bg-white/65 dark:bg-white/10 dark:hover:bg-white/14 border border-border text-text-main disabled:opacity-50 h-9 px-4 text-sm rounded-full w-full";
const INPUT_CLASS: &str = "w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 ease-out disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm";
const LABEL_CLASS: &str = "text-sm font-medium text-text-main";

#[component]
fn PasswordInput(
    #[prop(into)] label: &'static str,
    #[prop(into)] input_id: &'static str,
    #[prop(into)] autocomplete: &'static str,
    #[prop(into)] placeholder: &'static str,
    value: RwSignal<String>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col gap-1.5">
            <label for=input_id class=LABEL_CLASS>
                {label}
                <span class="text-red-500 ml-1">"*"</span>
            </label>
            <div class="relative">
                <input
                    id=input_id
                    type="password"
                    autocomplete=autocomplete
                    placeholder=placeholder
                    required
                    aria-required="true"
                    class=INPUT_CLASS
                    prop:value=value
                    on:input=move |ev| value.set(event_target_value(&ev))
                />
            </div>
        </div>
    }
}

#[component]
pub fn LoginPage() -> impl IntoView {
    let password = RwSignal::new(String::new()); // ponytail: hanya signal lokal sesaat, tidak disimpan.
    let new_password = RwSignal::new(String::new()); // ponytail: hanya signal lokal, tidak disimpan/dikirim.
    let error = RwSignal::new(String::new());
    let reset_hint = RwSignal::new(String::new());
    let retry_after = RwSignal::new(0);
    let submitting = RwSignal::new(false);
    let loading = RwSignal::new(true);
    let must_change = RwSignal::new(false);
    let has_password = RwSignal::new(false);
    let auth_mode = RwSignal::new("password".to_string());
    let sso_type = RwSignal::new("oidc".to_string());
    let oidc_configured = RwSignal::new(false);
    let saml_configured = RwSignal::new(false);
    // ponytail: salinan Copy untuk view agar tangkapan spawn/submit tidak merusak Fn pada <Show>.
    let (v_password, v_new_password, v_error, v_reset_hint, v_retry_after, v_submitting, v_loading, v_must_change, v_has_password, v_auth_mode, v_sso_type, v_oidc_configured, v_saml_configured) =
        (password, new_password, error, reset_hint, retry_after, submitting, loading, must_change, has_password, auth_mode, sso_type, oidc_configured, saml_configured);

    let is_sso_enabled =
        Signal::derive(move || ["sso", "oidc", "saml", "both"].contains(&v_auth_mode.get().as_str()));
    let active_sso_type = Signal::derive(move || {
        let t = v_sso_type.get();
        if t.is_empty() {
            if v_auth_mode.get() == "saml" {
                "saml".to_string()
            } else {
                "oidc".to_string()
            }
        } else {
            t
        }
    });
    let saml_available = Signal::derive(move || {
        is_sso_enabled.get() && active_sso_type.get() == "saml" && v_saml_configured.get()
    });
    let oidc_available = Signal::derive(move || {
        is_sso_enabled.get() && active_sso_type.get() == "oidc" && v_oidc_configured.get()
    });
    let sso_available = Signal::derive(move || saml_available.get() || oidc_available.get());
    let password_available = Signal::derive(move || {
        let mode = v_auth_mode.get();
        mode == "sso" || mode == "both" || !sso_available.get() || mode == "password"
    });

    let headline = Signal::derive(move || {
        if saml_available.get() {
            "Sign in with SAML 2.0 Single Sign-On"
        } else if oidc_available.get() {
            "Sign in with your OIDC provider to access the dashboard"
        } else {
            "Enter your password to access the dashboard"
        }
    });

    // ponytail: handleSetNewPassword/handleOidcLogin/handleSamlLogin tetap no-op di slice ini.
    let navigate = StoredValue::new(use_navigate());

    // Mount: ambil status auth nyata; gagal apa pun tetap di form dengan default has_password=false.
    // ponytail: binding asli hanya untuk spawn; view memakai salinan v_* sehingga <Show> tetap Fn.
    let mount_fired = RwSignal::new(false);
    Effect::new(move |_| {
        if mount_fired.get_untracked() {
            return;
        }
        mount_fired.set(true);
        let (hp, am, st, oc, sc, err, ld) =
            (has_password, auth_mode, sso_type, oidc_configured, saml_configured, error, loading);
        leptos::task::spawn_local(async move {
            match crate::api::get_json("/api/auth/status").await {
                Ok(v) => {
                    hp.set(v["hasPassword"].as_bool().unwrap_or(false));
                    am.set(v["authMode"].as_str().unwrap_or("password").to_string());
                    st.set(v["ssoType"].as_str().unwrap_or("oidc").to_string());
                    oc.set(v["oidcConfigured"].as_bool().unwrap_or(false));
                    sc.set(v["samlConfigured"].as_bool().unwrap_or(false));
                }
                Err(_) => {
                    err.set("Tidak dapat terhubung ke server.".to_string());
                }
            }
            ld.set(false);
        });
    });

    view! {
        {move || {
            if !v_has_password.get() && !v_loading.get() {
                view! {
                    <div class="min-h-dvh flex items-center justify-center bg-bg lg-stage lg-app-shell p-4 relative overflow-hidden">
                        <div class="lg-ambient" aria-hidden="true">
                            <span class="lg-blob lg-blob-1" />
                            <span class="lg-blob lg-blob-2" />
                            <span class="lg-blob lg-blob-3" />
                        </div>
                        <div class="relative z-10 w-full max-w-md">
                            <div class="text-center mb-8">
                                <h1 class="text-3xl font-bold text-primary mb-2">"9Router"</h1>
                                <p class="text-text-muted">{move || headline.get()}</p>
                            </div>

                            <div class=CARD_CLASS>
                                <Show when=move || v_must_change.get() fallback=move || view! {
                                    <div class="flex flex-col gap-4">
                                        // ponytail: tombol SAML asal redirect SSO; static preview -> disabled no-op.
                                        <Show when=move || saml_available.get()>
                                            <button
                                                type="button"
                                                disabled
                                                class=BTN_SECONDARY_CLASS
                                            >
                                                "Sign in with SAML SSO"
                                            </button>
                                        </Show>

                                        // ponytail: tombol OIDC asal redirect SSO; static preview -> disabled no-op.
                                        <Show when=move || oidc_available.get()>
                                            <button
                                                type="button"
                                                disabled
                                                class=BTN_SECONDARY_CLASS
                                            >
                                                "Sign in with OIDC"
                                            </button>
                                        </Show>

                                        <Show when=move || sso_available.get() && password_available.get()>
                                            <div class="h-px bg-border/60" />
                                        </Show>

                                        <Show when=move || password_available.get() fallback=move || view! {
                                            <Show when=move || !v_error.get().is_empty()>
                                                <p role="alert" class="text-xs text-red-700 dark:text-red-400">{move || v_error.get()}</p>
                                            </Show>
                                        }>
                                            <form
                                                class="flex flex-col gap-4"
                                                on:submit=move |ev: leptos::ev::SubmitEvent| {
                                                    ev.prevent_default();
                                                    if submitting.get_untracked() {
                                                        return;
                                                    }
                                                    submitting.set(true);
                                                    error.set(String::new());
                                                    let navigate = navigate.get_value();
                                                    leptos::task::spawn_local(async move {
                                                        match crate::api::post_json(
                                                            "/api/auth/login",
                                                            &json!({ "password": password.get_untracked() }),
                                                        )
                                                        .await
                                                        {
                                                            Ok(_) => {
                                                                let _ = navigate("/dashboard", Default::default());
                                                            }
                                                            Err(crate::api::ApiError::Network(_)) => {
                                                                error.set("Tidak dapat terhubung ke server.".to_string());
                                                            }
                                                            Err(crate::api::ApiError::Status(code, body)) => {
                                                                let parsed: serde_json::Value =
                                                                    serde_json::from_str(&body).unwrap_or(serde_json::json!({}));
                                                                error.set(
                                                                    parsed["error"]
                                                                        .as_str()
                                                                        .unwrap_or("Login gagal.")
                                                                        .to_string(),
                                                                );
                                                                if code == 429 {
                                                                    retry_after
                                                                        .set(parsed["retryAfter"].as_i64().unwrap_or(0));
                                                                }
                                                            }
                                                            Err(e) => {
                                                                error.set(e.to_string());
                                                            }
                                                        }
                                                        submitting.set(false);
                                                    });
                                                }
                                            >
                                                <Show when=move || !v_error.get().is_empty()>
                                                    <p role="alert" class="text-xs text-red-700 dark:text-red-400">{move || v_error.get()}</p>
                                                </Show>
                                                <Show when=move || is_sso_enabled.get() && !sso_available.get()>
                                                    <p class="text-xs text-amber-700 dark:text-amber-400 text-center">
                                                        {move || if active_sso_type.get() == "saml" { "SAML SSO" } else { "OIDC" }}
                                                        " login is enabled, but configuration is incomplete. Password login is still available for recovery."
                                                    </p>
                                                </Show>

                                                <Show when=move || v_auth_mode.get() == "both" && sso_available.get()>
                                                    <p class="text-xs text-text-muted text-center">
                                                        "Password and "
                                                        {move || if active_sso_type.get() == "saml" { "SAML SSO" } else { "OIDC" }}
                                                        " login are both enabled."
                                                    </p>
                                                </Show>

                                                <div class="flex flex-col gap-2">
                                                    <PasswordInput
                                                        label="Password"
                                                        input_id="login-password"
                                                        autocomplete="current-password"
                                                        placeholder="Enter password"
                                                        value=v_password
                                                    />
                                                    <Show when=move || v_retry_after.get() != 0>
                                                        <p role="status" class="text-xs text-amber-700 dark:text-amber-400">
                                                            "Locked. Retry in "
                                                            <span class="font-mono">{move || v_retry_after.get()}"s"</span>
                                                            "."
                                                        </p>
                                                    </Show>
                                                    <Show when=move || !v_reset_hint.get().is_empty()>
                                                        <p class="text-xs text-text-muted">
                                                            "Forgot password? Open "
                                                            <code class="bg-sidebar px-1 rounded">"9router"</code>
                                                            " CLI on the host → "
                                                            <b>"Settings"</b>
                                                            " → "
                                                            <b>"Reset Password to Default"</b>
                                                            "."
                                                        </p>
                                                    </Show>
                                                </div>

                                                <button type="submit" disabled=move || v_submitting.get() class=BTN_PRIMARY_CLASS>
                                                    {move || if v_retry_after.get() > 0 { format!("Wait {}s", v_retry_after.get()) } else { "Login".to_string() }}
                                                </button>

                                                <p class="text-xs text-center text-text-muted mt-2">
                                                    "Default password is "
                                                    <code class="bg-sidebar px-1 rounded">"123456"</code>
                                                </p>
                                                <Show when=move || !v_has_password.get()>
                                                    <p class="text-xs text-center text-amber-700 dark:text-amber-400">
                                                        "Security risk: no password set. You will be asked to set one when logging in remotely."
                                                    </p>
                                                </Show>
                                            </form>
                                        </Show>
                                    </div>
                                }>
                                    <form
                                        class="flex flex-col gap-4"
                                        on:submit=move |ev: leptos::ev::SubmitEvent| ev.prevent_default()
                                    >
                                        <p class="text-sm text-amber-700 dark:text-amber-400 text-center">
                                            "Set a new password before accessing the dashboard remotely."
                                        </p>
                                        <PasswordInput
                                            label="New password"
                                            input_id="login-new-password"
                                            autocomplete="new-password"
                                            placeholder="Enter new password"
                                            value=v_new_password
                                        />
                                        // ponytail: Set password asal mengirim password baru lewat API; static preview -> disabled no-op.
                                        <button type="submit" disabled class=BTN_PRIMARY_CLASS>
                                            "Set password"
                                        </button>
                                    </form>
                                </Show>
                            </div>
                        </div>
                    </div>
                }.into_any()
            } else {
                view! {
                    <div class="min-h-dvh flex items-center justify-center bg-bg lg-app-shell p-4">
                        <div class="text-center">
                            <div class="inline-block animate-spin rounded-full h-8 w-8 border-b-2 border-primary" />
                            <p class="text-text-muted mt-4">"Loading..."</p>
                        </div>
                    </div>
                }.into_any()
            }
        }}
    }
}
