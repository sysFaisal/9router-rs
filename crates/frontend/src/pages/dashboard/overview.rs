//! Port statis 1:1 dari `dashboard/page.vue` (7 baris).
//!
//! ponytail: halaman asal hanya me-render EndpointPageClient dengan machineId
//! server. getMachineId diganti string preview lokal; EndpointPageClient.vue
//! sudah terport di folder endpoint/ (L7, worker lain) dan dipakai apa adanya
//! saat koordinator menyambungkannya — di sini ditampilkan sebagai placeholder
//! visual kelas yang sama sampai komponen L7 tersedia.

use leptos::prelude::*;

use super::Card;

#[component]
pub fn DashboardOverviewPage() -> impl IntoView {
    // ponytail: static preview machine id; ganti dengan getMachineId asal saat endpoint area ini terport.
    let machine_id = "preview-machine";
    view! {
        // ponytail: ganti div di bawah dengan <EndpointPageClient machine_id=.. /> L7 saat terpasang.
        <div data-machine-id=machine_id class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
            <Card pad=super::Pad::Sm>
                <p class="text-sm text-text-muted">"Endpoint preview — machine "</p>
                <code class="font-mono text-sm text-text-main">{machine_id}</code>
            </Card>
        </div>
    }
}
