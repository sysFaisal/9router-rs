//! Port statis 1:1 dari `providers/new/page.vue`.
//!
//! ponytail: Create kini memanggil POST /api/providers nyata untuk node; OAuth tetap no-op.

use leptos::prelude::*;
use leptos_router::hooks::use_navigate;

use super::{Btn, BtnVariant, Card, SelectInput, TextInput, ToggleBtn};

const PREVIEW_PROVIDERS: &[(&str, &str, &str, &str)] = &[
    ("anthropic", "Anthropic", "#D97757", "psychology"),
    ("openai", "OpenAI", "#10A37F", "smart_toy"),
    ("gemini", "Gemini", "#4285F4", "auto_awesome"),
    ("openrouter", "OpenRouter", "#F97316", "router"),
    ("groq", "Groq", "#F55036", "bolt"),
    ("deepseek", "DeepSeek", "#4D6BFE", "search"),
];

#[component]
pub fn ProviderNewPage() -> impl IntoView {
    let (provider, set_provider) = signal(String::new());
    let (auth_method, set_auth_method) = signal("api_key".to_string());
    let (api_key, set_api_key) = signal(String::new());
    let (display_name, set_display_name) = signal(String::new());
    let (is_active, set_is_active) = signal(true);
    let (err_provider, set_err_provider) = signal(String::new());
    let (err_key, set_err_key) = signal(String::new());
    let creating = RwSignal::new(false);
    let navigate = StoredValue::new(use_navigate());

    let options: Vec<(String, String)> = PREVIEW_PROVIDERS
        .iter()
        .map(|(id, name, _, _)| (id.to_string(), name.to_string()))
        .collect();
    let selected = move || {
        PREVIEW_PROVIDERS
            .iter()
            .find(|(id, _, _, _)| *id == provider.get())
    };

    view! {
        <div class="max-w-2xl mx-auto">
            <div class="mb-8">
                <a href="/dashboard/providers" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4">
                    <span class="material-symbols-outlined text-lg">"arrow_back"</span>
                    "Back to Providers"
                </a>
                <h1 class="text-3xl font-semibold tracking-tight">"Add New Provider"</h1>
                <p class="text-text-muted mt-2">"Configure a new AI provider to use with your applications."</p>
            </div>

            <Card>
                <form
                    class="flex flex-col gap-6"
                    on:submit=move |ev| {
                        ev.prevent_default();
                        let provider_value = provider.get();
                        let auth_value = auth_method.get();
                        let provider_error = if provider_value.is_empty() { "Please select a provider".to_string() } else { String::new() };
                        let key_error = if auth_value == "api_key" && api_key.get().is_empty() { "API Key is required".to_string() } else { String::new() };
                        set_err_provider.set(provider_error.clone());
                        set_err_key.set(key_error.clone());
                        if !provider_error.is_empty() || !key_error.is_empty() {
                            return;
                        }
                        // ponytail: mode oauth2 tetap validasi lokal saja; tidak memanggil API node.
                        if auth_value != "api_key" || creating.get_untracked() {
                            return;
                        }
                        creating.set(true);
                        let display_value = display_name.get();
                        let body = serde_json::json!({
                            "type": provider_value,
                            "name": if display_value.trim().is_empty() { provider_value.clone() } else { display_value },
                            "prefix": provider_value,
                        });
                        let navigate = navigate.get_value();
                        leptos::task::spawn_local(async move {
                            match crate::api::post_json("/api/providers", &body).await {
                                Ok(_) => {
                                    let _ = navigate("/dashboard/providers", Default::default());
                                }
                                Err(crate::api::ApiError::Network(_)) => {
                                    set_err_provider.set("Tidak dapat terhubung ke server.".to_string());
                                }
                                Err(crate::api::ApiError::Status(_, body)) => {
                                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::json!({}));
                                    set_err_provider.set(parsed["error"].as_str().unwrap_or("Gagal membuat provider.").to_string());
                                }
                                Err(e) => {
                                    set_err_provider.set(e.to_string());
                                }
                            }
                            creating.set(false);
                        });
                    }
                >
                    <SelectInput
                        value=provider
                        label="Provider".to_string()
                        options=options
                        placeholder="Select a provider".to_string()
                        error=Signal::derive(move || err_provider.get())
                        on_change=Callback::new(move |v: String| { set_provider.set(v); set_err_provider.set(String::new()); })
                    />

                    {selected().map(|(_, name, color, icon)| view! {
                        <div class="flex items-center gap-3 p-4 rounded-[14px] lg-inset">
                            <div class="size-10 rounded-lg flex items-center justify-center bg-bg border border-border">
                                <span class="material-symbols-outlined text-xl" style=format!("color:{color}")>{(*icon).to_string()}</span>
                            </div>
                            <div>
                                <p class="font-medium">{(*name).to_string()}</p>
                                <p class="text-sm text-text-muted">"Selected provider"</p>
                            </div>
                        </div>
                    })}

                    <div class="flex flex-col gap-3">
                        <label class="text-sm font-medium">"Authentication Method "<span class="text-red-500">"*"</span></label>
                        <div class="flex gap-3">
                            {["api_key", "oauth2"].into_iter().map(|m| {
                                let label = if m == "api_key" { "API Key" } else { "OAuth2" };
                                let icon = if m == "api_key" { "key" } else { "lock" };
                                view! {
                                    <button
                                        type="button"
                                        class=move || format!("flex-1 flex items-center justify-center gap-2 p-4 rounded-lg border transition-all {}", if auth_method.get() == m { "border-brand-500 bg-brand-500/5 text-primary" } else { "border-border hover:border-brand-500/50" })
                                        on:click=move |_| set_auth_method.set(m.to_string())
                                    >
                                        <span class="material-symbols-outlined">{icon}</span>
                                        <span class="font-medium">{label}</span>
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    </div>

                    {move || (auth_method.get() == "api_key").then(|| view! {
                        <TextInput
                            value=api_key
                            label="API Key".to_string()
                            input_type="password".to_string()
                            placeholder="Enter your API key".to_string()
                            error=Signal::derive(move || err_key.get())
                            hint="Your API key will be encrypted and stored securely.".to_string()
                            required=true
                            on_input=Callback::new(move |v: String| { set_api_key.set(v); set_err_key.set(String::new()); })
                        />
                    })}

                    {move || (auth_method.get() == "oauth2").then(|| view! {
                        <div class="p-4 rounded-[14px] lg-inset">
                            <p class="text-sm text-text-muted mb-4">"Connect your account using OAuth2 authentication."</p>
                            // ponytail: OAuth connect asal memicu login provider; static preview -> disabled no-op.
                            <Btn variant=BtnVariant::Secondary icon="link".to_string() disabled=true>"Connect with OAuth2"</Btn>
                        </div>
                    })}

                    <TextInput
                        value=display_name
                        label="Display Name".to_string()
                        placeholder="e.g., Production API, Dev Environment".to_string()
                        hint="Optional. A friendly name to identify this configuration.".to_string()
                        on_input=Callback::new(move |v: String| set_display_name.set(v))
                    />

                    <ToggleBtn checked=is_active label="Active".to_string() description="Enable this provider for use in your applications".to_string() on_change=Callback::new(move |v: bool| set_is_active.set(v)) />

                    <div class="flex gap-3 pt-4 border-t border-border">
                        <a href="/dashboard/providers" class="flex-1">
                            <Btn variant=BtnVariant::Ghost class="w-full">"Cancel"</Btn>
                        </a>
                        // ponytail: Create kini memanggil POST /api/providers nyata; disabled hanya selama request.
                        <Btn class="flex-1" disabled=move || creating.get()>"Create Provider"</Btn>
                    </div>
                </form>
            </Card>
        </div>
    }
}
