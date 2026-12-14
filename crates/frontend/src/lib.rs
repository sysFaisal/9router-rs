pub mod api;
pub mod layout;
pub mod pages;
pub mod shared;

use leptos::prelude::*;
use leptos_router::{
    components::{ParentRoute, Redirect, Route, Router, Routes},
    path,
};
use wasm_bindgen::prelude::*;

use layout::DashboardLayout;
use pages::dashboard::{
    BasicChatPage, CliToolDetailPage, CliToolsPage, CombosPage, ConsoleLogPage,
    DashboardOverviewPage, EndpointPage, MediaComboPage, MediaProviderDetailPage,
    MediaProvidersPage, MitmPage, ProfilePage, PricingPage, ProviderDetailPage,
    ProviderNewPage, ProvidersPage, ProxyPoolsPage, PxpipePage, QuotaPage, SettingsPage,
    SkillsPage, TokenSaverPage, TranslatorPage, UsagePage,
};
use pages::{CallbackPage, LandingPage, LoginPage};

#[component]
fn DashboardShell() -> impl IntoView {
    view! {
        <DashboardLayout>
            <leptos_router::components::Outlet />
        </DashboardLayout>
    }
}

#[component]
pub fn App() -> impl IntoView {
    view! {
        <Router>
            <Routes fallback=|| view! { <div class="p-8 text-text-muted">"404 — halaman tidak ditemukan"</div> }>
                <Route path=path!("/") view=LandingPage />
                <Route path=path!("/landing") view=|| view! { <Redirect path="/"/> } />
                <Route path=path!("/login") view=LoginPage />
                <Route path=path!("/callback") view=CallbackPage />
                <ParentRoute path=path!("/dashboard") view=DashboardShell>
                    <Route path=path!("") view=DashboardOverviewPage />
                    <Route path=path!("providers") view=ProvidersPage />
                    <Route path=path!("providers/new") view=ProviderNewPage />
                    <Route path=path!("providers/:id") view=|| view! { <ProviderDetailPage /> } />
                    <Route path=path!("usage") view=UsagePage />
                    <Route path=path!("combos") view=CombosPage />
                    <Route path=path!("console-log") view=ConsoleLogPage />
                    <Route path=path!("basic-chat") view=BasicChatPage />
                    <Route path=path!("endpoint") view=EndpointPage />
                    <Route path=path!("quota") view=QuotaPage />
                    <Route path=path!("token-saver") view=TokenSaverPage />
                    <Route path=path!("translator") view=TranslatorPage />
                    <Route path=path!("proxy-pools") view=ProxyPoolsPage />
                    <Route path=path!("cli-tools") view=CliToolsPage />
                    <Route path=path!("cli-tools/:toolId") view=|| view! { <CliToolDetailPage /> } />
                    <Route path=path!("media-providers/web") view=|| view! { <MediaProvidersPage web_mode=true /> } />
                    <Route path=path!("media-providers/combo/:id") view=MediaComboPage />
                    <Route path=path!("media-providers/:kind/:id") view=|| view! { <MediaProviderDetailPage /> } />
                    <Route path=path!("media-providers/:kind") view=|| view! { <MediaProvidersPage /> } />
                    <Route path=path!("mitm") view=MitmPage />
                    <Route path=path!("pxpipe") view=PxpipePage />
                    <Route path=path!("skills") view=SkillsPage />
                    <Route path=path!("profile") view=ProfilePage />
                    <Route path=path!("settings") view=SettingsPage />
                    <Route path=path!("settings/pricing") view=PricingPage />
                </ParentRoute>
            </Routes>
        </Router>
    }
}

#[wasm_bindgen(start)]
pub fn main() {
    mount_to_body(App);
}
