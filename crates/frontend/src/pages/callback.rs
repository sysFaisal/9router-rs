// ponytail: callback statis 1:1 dari src/app/callback/page.vue. Asal membaca query
// (code/token/state/error/error_description), me-relay via postMessage/BroadcastChannel/
// localStorage, lalu window.close. Mode statis: tidak membaca query, tidak me-relay,
// tidak menutup jendela; tampil status pemrosesan statis setara tampilan asal.
use leptos::prelude::*;

// ponytail: status asal ref("processing") dengan transisi error/manual/success/done.
// Status statis tetap "processing" sampai koordinator mengintegrasikan leptos_router
// dan pembacaan query; tampilannya memakai cabang processing asal.
#[component]
pub fn CallbackPage() -> impl IntoView {
    let status = RwSignal::new("processing".to_string());

    view! {
        <div class="min-h-screen flex items-center justify-center bg-bg">
            <div class="text-center p-8 max-w-md">
                <Show when=move || status.get() == "processing" fallback=move || view! {
                    <Show when=move || status.get() == "success" || status.get() == "done" fallback=move || view! {
                        <Show when=move || status.get() == "error" fallback=move || view! {
                            <div class="size-16 mx-auto mb-4 rounded-full bg-yellow-100 dark:bg-yellow-900/30 flex items-center justify-center">
                                <span class="material-symbols-outlined text-3xl text-yellow-600">"info"</span>
                            </div>
                            <h1 class="text-xl font-semibold mb-2">"Copy This URL"</h1>
                            <p class="text-text-muted mb-4">
                                "Please copy the URL from the address bar and paste it in the application."
                            </p>
                            <div class="bg-surface border border-border rounded-lg p-3 text-left">
                                // ponytail: asal window.location.href; static preview -> kosong no-op.
                                <code class="text-xs break-all"></code>
                            </div>
                        }>
                            <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
                                <span class="material-symbols-outlined text-3xl text-red-600">"error"</span>
                            </div>
                            <h1 class="text-xl font-semibold mb-2">"Authorization Failed"</h1>
                            // ponytail: asal route.query.error_description || error; static preview -> teks default asal.
                            <p class="text-text-muted break-words">"The authorization was not completed."</p>
                        </Show>
                    }>
                        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
                            <span class="material-symbols-outlined text-3xl text-green-600">"check_circle"</span>
                        </div>
                        <h1 class="text-xl font-semibold mb-2">"Authorization Successful!"</h1>
                        <p class="text-text-muted">
                            {move || if status.get() == "success" { "This window will close automatically..." } else { "You can close this tab now." }}
                        </p>
                    </Show>
                }>
                    <div class="size-16 mx-auto mb-4 rounded-full bg-brand-500/10 flex items-center justify-center">
                        <span class="material-symbols-outlined text-3xl text-primary animate-spin">"progress_activity"</span>
                    </div>
                    <h1 class="text-xl font-semibold mb-2">"Processing..."</h1>
                    <p class="text-text-muted">"Please wait while we complete the authorization."</p>
                </Show>
            </div>
        </div>
    }
}
