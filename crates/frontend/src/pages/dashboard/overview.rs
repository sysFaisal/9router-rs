//! Port dari `dashboard/page.vue` (7 baris).
//!
//! ponytail: overview kini me-render EndpointPage nyata (keys CRUD aktif); machineId preview dihapus.

use leptos::prelude::*;

use super::EndpointPage;

#[component]
pub fn DashboardOverviewPage() -> impl IntoView {
    view! {
        <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
            <EndpointPage />
        </div>
    }
}
