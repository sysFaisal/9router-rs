// ponytail: port 1:1 dari src/shared/components/EditConnectionModal.vue. Save/validate/test/reconnect asal memanggil API/OAuth — dibuat disabled/no-op (tidak mengirim/menyimpan kredensial); Cancel/close tetap lokal. Prop `proxy_pools` dipertahankan setara API asal (asal tidak merender UI proxy di modal ini). Helper azureDeployment.js asal disalin lokal karena modul itu belum terport di repo target. Select shared belum terport di Leptos — select region memakai elemen <select> lokal dengan kelas Select.vue persis.
use leptos::prelude::*;

use crate::shared::modal::{Modal, ModalSize};
use crate::shared::{Button, ButtonVariant, Input};

/// Opsi region provider (setara elemen `regions` AI_PROVIDERS Vue).
#[derive(Clone, Debug, Default)]
pub struct ProviderRegion {
    pub id: String,
    pub label: String,
}

/// Koneksi yang diedit (preview kecil setara `connection` Vue).
#[derive(Clone, Debug, Default)]
pub struct ConnectionPreview {
    pub name: String,
    pub email: String,
    pub provider: String,
    pub auth_type: String,
    pub priority: i64,
    pub is_active: bool,
    /// true untuk credentialForm "aws" (Bedrock).
    pub credential_form_aws: bool,
    /// true untuk prefix openai-compatible-/anthropic-compatible-.
    pub is_compatible: bool,
    pub regions: Vec<ProviderRegion>,
    pub azure_endpoint: String,
    pub azure_api_version: String,
    pub azure_deployment: String,
    pub azure_deployment_mode: String,
    pub azure_deployment_names: String,
    pub azure_organization: String,
    pub cloudflare_account_id: String,
    pub aws_profile: String,
    pub aws_region: String,
    pub aws_access_key_id: String,
}

fn parse_azure_deployment_names(names: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names.split(',') {
        let t = n.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// Select lokal setara Select.vue (properti label/options/placeholder/error/hint/disabled/required).
// ponytail: Select shared belum terport di Leptos — komponen lokal setara Select.vue; ganti dengan Select shared saat tersedia.
#[component]
fn LocalSelect(
    #[prop(into)] value: Signal<String>,
    #[prop(optional, into)] label: Option<String>,
    #[prop(default = Vec::new())] options: Vec<(String, String)>,
    #[prop(default = "Select an option".to_string(), into)] placeholder: String,
    #[prop(default = false)] disabled: bool,
    #[prop(optional)] on_change: Option<Callback<String>>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col gap-1.5">
            {label.map(|l| view! { <label class="text-sm font-medium text-text-main">{l}</label> })}
            <div class="relative">
                <select
                    disabled=disabled
                    class="w-full py-2.5 px-3.5 pr-10 text-sm text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm"
                    prop:value=move || value.get()
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        if let Some(cb) = on_change {
                            cb.run(v);
                        }
                    }
                >
                    <option value="" disabled>{placeholder}</option>
                    {options.into_iter().map(|(v, l)| view! { <option value=v>{l}</option> }).collect_view()}
                </select>
            </div>
        </div>
    }
}

/// Field pool deployment Azure lokal setara AzureDeploymentPoolFields.vue (Select + Input).
// ponytail: AzureDeploymentPoolFields shared belum terport di Leptos — subkomponen lokal setara; ganti dengan komponen shared saat tersedia.
#[component]
fn AzurePoolFields(
    #[prop(into)] mode: Signal<String>,
    #[prop(into)] names: Signal<String>,
    #[prop(optional)] on_mode_change: Option<Callback<String>>,
    #[prop(optional)] on_names_change: Option<Callback<String>>,
) -> impl IntoView {
    view! {
        <LocalSelect
            value=mode
            label="Deployment Routing".to_string()
            options=vec![
                ("fixed".to_string(), "Single deployment".to_string()),
                ("pool".to_string(), "Deployment pool".to_string()),
            ]
            on_change=on_mode_change.unwrap_or_else(|| Callback::new(|_| {}))
        />
        {move || (mode.get() == "pool").then(|| view! {
            <Input value=names label="Deployment Names".to_string() hint="Enter the Azure deployment names separated by commas.".to_string() on_input=Callback::new(move |v: String| { if let Some(cb) = on_names_change { cb.run(v); } }) />
        })}
    }
}

/// Port EditConnectionModal.vue: form edit koneksi (nama, priority, API key, Azure, AWS Bedrock, region).
///
/// Props: `open` signal, `connection: Option<ConnectionPreview>` (None = modal tidak tampil seperti Vue), `proxy_pools` (diterima untuk kompatibilitas, tidak dirender), `on_close`, `on_save`/`on_reconnect` (tidak terpanggil di mode statis; tombolnya disabled).
// ponytail: handleTest asal memanggil endpoint test koneksi — dibuat no-op; tombol Test Connection disabled, tanpa sukses palsu.
// ponytail: handleValidate asal mengirim API key ke endpoint validate — dibuat no-op; tombol Check disabled, kredensial tidak dikirim/tidak disimpan.
// ponytail: handleSubmit asal memvalidasi lalu menyimpan perubahan koneksi termasuk kredensial — dibuat no-op; tombol Save disabled, tidak ada yang disimpan.
// ponytail: Reconnect asal menjalankan ulang login OAuth provider — dibuat disabled/no-op.
#[component]
pub fn EditConnectionModal(
    #[prop(into)] open: Signal<bool>,
    #[prop(optional)] connection: Option<ConnectionPreview>,
    #[prop(default = Vec::new())] proxy_pools: Vec<String>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(optional)] on_save: Option<Callback<()>>,
    #[prop(optional)] on_reconnect: Option<Callback<()>>,
) -> impl IntoView {
    let _ = (proxy_pools, on_save);
    let conn = connection.unwrap_or_default();
    let is_oauth = conn.auth_type == "oauth";
    let is_azure = conn.provider == "azure";
    let is_cloudflare = conn.provider == "cloudflare-ai";
    let uses_aws = conn.credential_form_aws;
    let is_compatible = conn.is_compatible;
    let regions = conn.regions.clone();
    let has_regions = !regions.is_empty();
    let region_options: Vec<(String, String)> = regions
        .iter()
        .map(|r| (r.id.clone(), r.label.clone()))
        .collect();

    let (name, set_name) = signal(conn.name.clone());
    let (priority, set_priority) = signal(conn.priority.to_string());
    let (api_key, set_api_key) = signal(String::new());
    let (azure_endpoint, set_azure_endpoint) = signal(conn.azure_endpoint.clone());
    let (azure_api_version, set_azure_api_version) = signal(if conn.azure_api_version.is_empty() {
        "2024-10-01-preview".to_string()
    } else {
        conn.azure_api_version.clone()
    });
    let (azure_deployment, set_azure_deployment) = signal(conn.azure_deployment.clone());
    let (azure_mode, set_azure_mode) = signal(if conn.azure_deployment_mode.is_empty() {
        "fixed".to_string()
    } else {
        conn.azure_deployment_mode.clone()
    });
    let azure_pool_preview = parse_azure_deployment_names(&conn.azure_deployment_names);
    let (azure_names, set_azure_names) = signal(conn.azure_deployment_names.clone());
    let _ = azure_pool_preview;
    let (azure_org, set_azure_org) = signal(conn.azure_organization.clone());
    let (aws_profile, set_aws_profile) = signal(conn.aws_profile.clone());
    let (aws_region, set_aws_region) = signal(conn.aws_region.clone());
    let (aws_key_id, set_aws_key_id) = signal(conn.aws_access_key_id.clone());
    let (aws_token, set_aws_token) = signal(String::new());
    let (clear_token, set_clear_token) = signal(false);
    let (region, set_region) = signal(regions.first().map(|r| r.id.clone()).unwrap_or_default());
    let email = conn.email.clone();
    let close = on_close;
    let has_reconnect = on_reconnect.is_some();
    let handle_close = move |_| {
        if let Some(cb) = close {
            cb.run(());
        }
    };

    view! {
        <Modal
            open=open
            title="Edit Connection".to_string()
            size=ModalSize::Md
            on_close=Callback::new(move |_| {
                if let Some(cb) = close {
                    cb.run(());
                }
            })
        >
            <div class="flex flex-col gap-4">
                <Input value=name label="Name".to_string() placeholder=(if is_oauth { "Account name" } else { "Production Key" }).to_string() on_input=Callback::new(move |v: String| set_name.set(v)) />
                {(is_oauth && !email.is_empty()).then(|| view! {
                    <div class="bg-sidebar/50 p-3 rounded-lg">
                        <p class="text-sm text-text-muted mb-1">"Email"</p>
                        <p class="font-medium">{email.clone()}</p>
                    </div>
                })}
                <Input value=priority label="Priority".to_string() r#type="number".to_string() on_input=Callback::new(move |v: String| set_priority.set(v)) />

                {(!is_oauth).then(|| view! {
                    <div class="flex flex-col gap-4">
                        <div class="flex gap-2">
                            <Input value=api_key label="API Key".to_string() r#type="password".to_string() placeholder="Enter new API key".to_string() hint="Leave blank to keep the current API key.".to_string() class="flex-1".to_string() on_input=Callback::new(move |v: String| set_api_key.set(v)) />
                            <div class="pt-6">
                                // ponytail: Check asal memvalidasi API key ke API — dibuat disabled/no-op; kredensial tidak dikirim.
                                <Button variant=ButtonVariant::Secondary disabled=true>"Check"</Button>
                            </div>
                        </div>
                    </div>
                })}

                {is_azure.then(|| view! {
                    <div class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
                        <h3 class="font-semibold mb-3 text-sm">"Azure OpenAI Configuration"</h3>
                        <div class="flex flex-col gap-3">
                            <Input value=azure_endpoint label="Azure Endpoint".to_string() placeholder="https://your-resource.openai.azure.com".to_string() hint="Your Azure OpenAI resource endpoint URL".to_string() on_input=Callback::new(move |v: String| set_azure_endpoint.set(v)) />
                            <Input value=azure_deployment label="Deployment Name".to_string() placeholder="gpt-4".to_string() hint="The deployment name in your Azure resource".to_string() on_input=Callback::new(move |v: String| set_azure_deployment.set(v)) />
                            <Input value=azure_api_version label="API Version".to_string() placeholder="2024-10-01-preview".to_string() hint="Azure OpenAI API version to use".to_string() on_input=Callback::new(move |v: String| set_azure_api_version.set(v)) />
                            <AzurePoolFields mode=azure_mode names=azure_names on_mode_change=Callback::new(move |v: String| set_azure_mode.set(v)) on_names_change=Callback::new(move |v: String| set_azure_names.set(v)) />
                            <Input value=azure_org label="Organization".to_string() placeholder="Organization ID".to_string() hint="Required for billing".to_string() on_input=Callback::new(move |v: String| set_azure_org.set(v)) />
                        </div>
                    </div>
                })}

                {uses_aws.then(|| view! {
                    <div class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
                        <h3 class="font-semibold mb-3 text-sm">"AWS Bedrock Credentials"</h3>
                        <div class="flex flex-col gap-3">
                            <Input value=aws_profile label="AWS Profile (SSO — recommended)".to_string() placeholder="my-sso-profile".to_string() hint="Clear this to use static keys instead; a profile takes precedence.".to_string() on_input=Callback::new(move |v: String| set_aws_profile.set(v)) />
                            <Input value=aws_region label="Region".to_string() placeholder="us-east-1".to_string() on_input=Callback::new(move |v: String| set_aws_region.set(v)) />
                            <Input value=aws_key_id label="Access Key ID (only for static keys)".to_string() placeholder="AKIA...".to_string() on_input=Callback::new(move |v: String| set_aws_key_id.set(v)) />
                            <Input value=aws_token label="Session Token (only for temporary ASIA… keys)".to_string() r#type="password".to_string() placeholder="FwoGZXIvYXdz...".to_string() hint="Leave blank to keep the saved token. Enter a new token to replace it.".to_string() disabled=clear_token.get() on_input=Callback::new(move |v: String| set_aws_token.set(v)) />
                            <label class="flex items-center gap-2 text-sm text-text-muted">
                                <input type="checkbox" prop:checked=move || clear_token.get() on:change=move |ev| {
                                    let checked = event_target_checked(&ev);
                                    set_clear_token.set(checked);
                                    if checked { set_aws_token.set(String::new()); }
                                } />
                                "Remove saved session token"
                            </label>
                        </div>
                    </div>
                })}

                {has_regions.then(|| view! {
                    <LocalSelect value=region label="Region".to_string() options=region_options.clone() on_change=Callback::new(move |v: String| set_region.set(v)) />
                })}

                {(!is_compatible && !is_azure && !is_cloudflare).then(|| view! {
                    <div class="flex items-center gap-3">
                        // ponytail: Test Connection asal memanggil endpoint test — dibuat disabled/no-op; tanpa hasil sukses palsu.
                        <Button variant=ButtonVariant::Secondary disabled=true>"Test Connection"</Button>
                        {(is_oauth && has_reconnect).then(|| view! {
                            // ponytail: Reconnect asal menjalankan ulang login OAuth provider — dibuat disabled/no-op.
                            <Button variant=ButtonVariant::Secondary icon="sync".to_string() disabled=true>"Reconnect"</Button>
                        })}
                    </div>
                })}

                <div class="flex gap-2">
                    // ponytail: Save asal menyimpan perubahan koneksi termasuk kredensial via callback/API — dibuat disabled/no-op; tidak ada yang disimpan.
                    <Button full_width=true disabled=true>"Save"</Button>
                    <Button variant=ButtonVariant::Ghost full_width=true onclick=Callback::new(handle_close)>"Cancel"</Button>
                </div>
            </div>
        </Modal>
    }
}
