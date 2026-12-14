// ponytail: landing statis 1:1 dari src/app/landing/page.vue + components (Navigation,
// HeroSection, Features, HowItWorks, FlowAnimation, GetStarted, Footer, AnimatedBackground)
// digabung dalam satu file. Navigasi router (/dashboard) dan copy npx dibuat disabled/no-op
// sampai router terport; tautan eksternal GitHub/NPM/README dipertahankan.
use leptos::prelude::*;

// ponytail: keyframes float/dash/blob asal inline <style> di page.vue/AnimatedBackground.vue.
// globals.css Leptos hanya memuat [class*="animate-blob"] reduced-motion tanpa @keyframes blob
// dan tanpa float/dash; bila integrasi memindahkan keyframes ke globals.css, <style> ini dihapus.
const LANDING_KEYFRAMES: &str = "\
@keyframes float { 0%, 100% { transform: translateY(0); } 50% { transform: translateY(-10px); } }\
@keyframes dash { to { stroke-dashoffset: -20; } }\
@keyframes blob { 0%, 100% { transform: translate(0, 0) scale(1); } 33% { transform: translate(30px, -50px) scale(1.1); } 66% { transform: translate(-20px, 20px) scale(0.9); } }\
.animate-blob { animation: blob 20s ease-in-out infinite; }\
.animate-blob-delayed-1 { animation: blob 22s ease-in-out 2s infinite; }\
.animate-blob-delayed-2 { animation: blob 25s ease-in-out 4s infinite; }";

const GRID_STYLE: &str = "background-image: linear-gradient(to right, #e56a4a 1px, transparent 1px), linear-gradient(to bottom, #e56a4a 1px, transparent 1px); background-size: 50px 50px;";
const VIGNETTE_STYLE: &str =
    "background: radial-gradient(circle at center, transparent 0%, rgba(24, 20, 17, 0.4) 100%);";

// ponytail: AnimatedBackground.vue tidak dipakai page.vue asal (latar inline di page.vue dipakai).
// Dipertahankan sebagai komponen internal bila koordinator ingin memakai versi 0.08/-z-10 ini.
#[allow(dead_code)]
#[component]
fn AnimatedBackground() -> impl IntoView {
    view! {
        <div class="fixed inset-0 -z-10 overflow-hidden pointer-events-none">
            <div class="absolute inset-0 opacity-[0.08]" style=GRID_STYLE />
            <div class="absolute -top-20 left-1/4 w-[600px] h-[600px] bg-[#e56a4a]/20 rounded-full blur-[120px] animate-blob" />
            <div class="absolute top-1/3 -right-20 w-[500px] h-[500px] bg-purple-500/15 rounded-full blur-[120px] animate-blob-delayed-1" />
            <div class="absolute -bottom-20 left-1/2 w-[550px] h-[550px] bg-blue-500/12 rounded-full blur-[120px] animate-blob-delayed-2" />
            <div class="absolute inset-0" style=VIGNETTE_STYLE />
        </div>
    }
}

#[component]
fn Navigation() -> impl IntoView {
    let mobile_menu_open = RwSignal::new(false);

    view! {
        <nav class="fixed top-0 z-50 w-full bg-[#1a1a1a]/80 backdrop-blur-md border-b border-[#3a3a3a]">
            <div class="max-w-7xl mx-auto px-6 h-16 flex items-center justify-between">
                // ponytail: klik logo asal router.push('/'); static preview -> no-op.
                <button
                    type="button"
                    class="flex items-center gap-3 cursor-pointer bg-transparent border-none p-0"
                    aria-label="Navigate to home"
                >
                    <div class="size-8 rounded bg-linear-to-br from-brand-500 to-brand-700 flex items-center justify-center text-white">
                        <span class="material-symbols-outlined text-[20px]">"hub"</span>
                    </div>
                    <h2 class="text-white text-xl font-bold tracking-tight">"9Router"</h2>
                </button>

                <div class="hidden md:flex items-center gap-8">
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#features">"Features"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#how-it-works">"How it Works"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router#readme" target="_blank" rel="noopener noreferrer">"Docs"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors flex items-center gap-1" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">
                        "GitHub"
                        <span class="material-symbols-outlined text-[14px]">"open_in_new"</span>
                    </a>
                </div>

                <div class="flex items-center gap-4">
                    // ponytail: asal router.push('/dashboard'); static preview -> disabled no-op.
                    <button
                        disabled
                        class="hidden sm:flex h-9 items-center justify-center rounded-lg px-4 bg-[#e56a4a] hover:bg-[#c24a2f] transition-all text-white text-sm font-bold shadow-[var(--shadow-soft)] hover:shadow-[var(--shadow-soft)]"
                    >
                        "Get Started"
                    </button>
                    <button
                        type="button"
                        class="md:hidden text-white p-2 -mr-2"
                        aria-label=move || if mobile_menu_open.get() { "Close navigation" } else { "Open navigation" }
                        aria-expanded=move || if mobile_menu_open.get() { "true" } else { "false" }
                        aria-controls="landing-mobile-menu"
                        on:click=move |_| mobile_menu_open.update(|open| *open = !*open)
                    >
                        <span class="material-symbols-outlined">
                            {move || if mobile_menu_open.get() { "close" } else { "menu" }}
                        </span>
                    </button>
                </div>
            </div>

            <div
                id="landing-mobile-menu"
                class="md:hidden border-t border-[#3a3a3a] bg-[#1a1a1a]/95 backdrop-blur-md"
                hidden=move || !mobile_menu_open.get()
            >
                <div class="flex flex-col gap-4 p-6">
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#features" on:click=move |_| mobile_menu_open.set(false)>"Features"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#how-it-works" on:click=move |_| mobile_menu_open.set(false)>"How it Works"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router#readme" target="_blank" rel="noopener noreferrer">"Docs"</a>
                    <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">"GitHub"</a>
                    // ponytail: asal router.push('/dashboard'); static preview -> disabled no-op.
                    <button disabled class="h-9 rounded-lg bg-[#e56a4a] hover:bg-[#c24a2f] text-white text-sm font-bold">
                        "Get Started"
                    </button>
                </div>
            </div>
        </nav>
    }
}

#[component]
fn HeroSection() -> impl IntoView {
    view! {
        <section class="relative pt-32 pb-20 px-6 min-h-[90vh] flex flex-col items-center justify-center overflow-hidden">
            <div class="absolute top-0 left-1/2 -translate-x-1/2 w-[1000px] h-[500px] bg-[#e56a4a]/10 rounded-full blur-[120px] pointer-events-none" />

            <div class="relative z-10 max-w-4xl w-full text-center flex flex-col items-center gap-8">
                <div class="inline-flex items-center gap-2 rounded-full border border-[#3a3a3a] bg-[#262626]/50 px-3 py-1 text-xs font-medium text-[#e56a4a]">
                    <span class="flex h-2 w-2 rounded-full bg-[#e56a4a] animate-pulse" />
                    "v1.0 is now live"
                </div>

                <h1 class="text-5xl md:text-7xl font-semibold leading-[1.1] tracking-tight">
                    "One Endpoint for "
                    <br />
                    <span class="text-[#e56a4a]">"All AI Providers"</span>
                </h1>

                <p class="text-lg md:text-xl text-white/60 max-w-2xl mx-auto font-light">
                    "AI endpoint proxy with web dashboard - A JavaScript port of CLIProxyAPI. Works seamlessly with Claude Code, OpenAI Codex, Cline, RooCode, and other CLI tools."
                </p>

                <div class="flex flex-wrap items-center justify-center gap-4 w-full">
                    // ponytail: asal router.push('/dashboard'); static preview -> disabled no-op.
                    <button
                        disabled
                        class="h-12 px-8 rounded-lg bg-[#e56a4a] hover:bg-[#c24a2f] text-white text-base font-bold transition-all shadow-[var(--shadow-soft)] flex items-center gap-2"
                    >
                        <span class="material-symbols-outlined">"rocket_launch"</span>
                        "Get Started"
                    </button>
                    <a
                        href="https://github.com/decolua/9router"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="h-12 px-8 rounded-lg border border-[#3a3a3a] bg-[#262626] hover:bg-[#3a3a3a] text-white text-base font-bold transition-all flex items-center gap-2"
                    >
                        <span class="material-symbols-outlined">"code"</span>
                        "View on GitHub"
                    </a>
                </div>
            </div>
        </section>
    }
}

struct Feature {
    icon: &'static str,
    title: &'static str,
    desc: &'static str,
    border: &'static str,
    bg: &'static str,
    icon_bg: &'static str,
    icon_text: &'static str,
    title_hover: &'static str,
}

const FEATURES: [Feature; 8] = [
    Feature {
        icon: "link",
        title: "Unified Endpoint",
        desc: "Access all providers via a single standard API URL.",
        border: "hover:border-blue-500/50",
        bg: "hover:bg-blue-500/5",
        icon_bg: "bg-blue-500/10",
        icon_text: "text-blue-500",
        title_hover: "group-hover:text-blue-400",
    },
    Feature {
        icon: "bolt",
        title: "Easy Setup",
        desc: "Get up and running in minutes with npx command.",
        border: "hover:border-orange-500/50",
        bg: "hover:bg-orange-500/5",
        icon_bg: "bg-orange-500/10",
        icon_text: "text-orange-500",
        title_hover: "group-hover:text-orange-400",
    },
    Feature {
        icon: "shield_with_heart",
        title: "Model Fallback",
        desc: "Automatically switch providers on failure or high latency.",
        border: "hover:border-rose-500/50",
        bg: "hover:bg-rose-500/5",
        icon_bg: "bg-rose-500/10",
        icon_text: "text-rose-500",
        title_hover: "group-hover:text-rose-400",
    },
    Feature {
        icon: "monitoring",
        title: "Usage Tracking",
        desc: "Detailed analytics and cost monitoring across all models.",
        border: "hover:border-purple-500/50",
        bg: "hover:bg-purple-500/5",
        icon_bg: "bg-purple-500/10",
        icon_text: "text-purple-500",
        title_hover: "group-hover:text-purple-400",
    },
    Feature {
        icon: "key",
        title: "OAuth & API Keys",
        desc: "Securely manage credentials in one vault.",
        border: "hover:border-amber-500/50",
        bg: "hover:bg-amber-500/5",
        icon_bg: "bg-amber-500/10",
        icon_text: "text-amber-500",
        title_hover: "group-hover:text-amber-400",
    },
    Feature {
        icon: "cloud_sync",
        title: "Cloud Sync",
        desc: "Sync your configurations across devices instantly.",
        border: "hover:border-sky-500/50",
        bg: "hover:bg-sky-500/5",
        icon_bg: "bg-sky-500/10",
        icon_text: "text-sky-500",
        title_hover: "group-hover:text-sky-400",
    },
    Feature {
        icon: "terminal",
        title: "CLI Support",
        desc: "Works with Claude Code, Codex, Cline, Cursor, and more.",
        border: "hover:border-emerald-500/50",
        bg: "hover:bg-emerald-500/5",
        icon_bg: "bg-emerald-500/10",
        icon_text: "text-emerald-500",
        title_hover: "group-hover:text-emerald-400",
    },
    Feature {
        icon: "dashboard",
        title: "Dashboard",
        desc: "Visual dashboard for real-time traffic analysis.",
        border: "hover:border-fuchsia-500/50",
        bg: "hover:bg-fuchsia-500/5",
        icon_bg: "bg-fuchsia-500/10",
        icon_text: "text-fuchsia-500",
        title_hover: "group-hover:text-fuchsia-400",
    },
];

#[component]
fn Features() -> impl IntoView {
    view! {
        <section class="py-24 px-6" id="features">
            <div class="max-w-7xl mx-auto">
                <div class="mb-16">
                    <h2 class="text-3xl md:text-4xl font-bold mb-4">"Powerful Features"</h2>
                    <p class="text-white/60 max-w-xl text-lg">
                        "Everything you need to manage your AI infrastructure in one place, built for scale."
                    </p>
                </div>

                <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
                    {FEATURES.iter().map(|feature| {
                        let class = format!(
                            "p-6 rounded-xl bg-[#262626] border border-[#3a3a3a] {} {} transition-all duration-300 group",
                            feature.border, feature.bg
                        );
                        let icon_box_class = format!(
                            "w-10 h-10 rounded-lg {} flex items-center justify-center mb-4 {} group-hover:scale-110 transition-transform duration-300",
                            feature.icon_bg, feature.icon_text
                        );
                        let title_class = format!(
                            "text-lg font-bold mb-2 {} transition-colors",
                            feature.title_hover
                        );

                        view! {
                            <div class=class>
                                <div class=icon_box_class>
                                    <span class="material-symbols-outlined">{feature.icon}</span>
                                </div>
                                <h3 class=title_class>{feature.title}</h3>
                                <p class="text-sm text-white/60 leading-relaxed">{feature.desc}</p>
                            </div>
                        }
                    }).collect::<Vec<_>>()}
                </div>
            </div>
        </section>
    }
}

struct CliTool {
    id: &'static str,
    name: &'static str,
    image: &'static str,
}

const CLI_TOOLS: [CliTool; 4] = [
    CliTool {
        id: "claude",
        name: "Claude Code",
        image: "/providers/claude.png",
    },
    CliTool {
        id: "codex",
        name: "OpenAI Codex",
        image: "/providers/codex.png",
    },
    CliTool {
        id: "cline",
        name: "Cline",
        image: "/providers/cline.png",
    },
    CliTool {
        id: "cursor",
        name: "Cursor",
        image: "/providers/cursor.png",
    },
];

struct Provider {
    id: &'static str,
    name: &'static str,
    color: &'static str,
    text_color: &'static str,
}

const PROVIDERS: [Provider; 4] = [
    Provider {
        id: "openai",
        name: "OpenAI",
        color: "bg-emerald-500",
        text_color: "text-white",
    },
    Provider {
        id: "anthropic",
        name: "Anthropic",
        color: "bg-orange-400",
        text_color: "text-white",
    },
    Provider {
        id: "gemini",
        name: "Gemini",
        color: "bg-blue-500",
        text_color: "text-white",
    },
    Provider {
        id: "github",
        name: "GitHub Copilot",
        color: "bg-gray-700",
        text_color: "text-white",
    },
];

#[component]
fn FlowAnimation() -> impl IntoView {
    // ponytail: asal setInterval 2s menggerakkan activeFlow; mode statis tanpa timer jaringan/polling
    // memakai indeks statis 0, jadi provider pertama tetap tampil aktif seperti frame pertama asal.
    let active_flow = RwSignal::new(0);

    view! {
        <div class="mt-16 w-full max-w-4xl relative h-[360px] hidden md:flex items-center justify-center animate-[float_6s_ease-in-out_infinite]">
            <div class="relative z-20 w-32 h-32 rounded-full bg-[#262626] border-2 border-[#e56a4a] shadow-[var(--shadow-soft)] flex flex-col items-center justify-center gap-1 group cursor-pointer hover:scale-105 transition-transform duration-500">
                <span class="material-symbols-outlined text-4xl text-[#e56a4a]">"hub"</span>
                <span class="text-xs font-bold text-white tracking-widest uppercase">"9Router"</span>
                <div class="absolute inset-0 rounded-full border border-[#e56a4a]/30 animate-ping opacity-20" />
            </div>

            <div class="absolute left-0 top-1/2 -translate-y-1/2 flex flex-col gap-7">
                {CLI_TOOLS.iter().map(|tool| {
                    let fallback = tool.name.chars().take(2).collect::<String>().to_uppercase();
                    view! {
                        <div class="flex items-center gap-3 opacity-70 hover:opacity-100 transition-opacity group">
                            <div class="w-16 h-16 rounded-2xl bg-[#262626] border border-[#3a3a3a] flex items-center justify-center overflow-hidden p-2 hover:border-[#e56a4a]/50 transition-all hover:scale-105">
                                // ponytail: ProviderIcon.vue dipakai FlowAnimation asal; di sini <img> statis
                                // dengan fallback 2 huruf bila gambar gagal dimuat (src tetap /providers/*.png asal).
                                <img
                                    src=tool.image
                                    alt=tool.name
                                    width="48"
                                    height="48"
                                    class="object-contain rounded-xl max-w-[48px] max-h-[48px]"
                                    loading="lazy"
                                    decoding="async"
                                    on:error=move |_| {}
                                />
                                <span hidden>{fallback}</span>
                            </div>
                        </div>
                    }
                }).collect::<Vec<_>>()}
            </div>

            <svg class="absolute inset-0 w-full h-full z-10 pointer-events-none stroke-yellow-700" xmlns="http://www.w3.org/2000/svg">
                <path class="animate-[dash_2s_linear_infinite]" d="M 60 50 C 250 70, 250 180, 360 180" fill="none" stroke-dasharray="5,5" stroke-width="2" />
                <path class="animate-[dash_2s_linear_infinite]" d="M 60 140 C 250 140, 250 180, 360 180" fill="none" stroke-dasharray="5,5" stroke-width="2" />
                <path class="animate-[dash_2s_linear_infinite]" d="M 60 210 C 250 210, 250 180, 360 180" fill="none" stroke-dasharray="5,5" stroke-width="2" />
                <path class="animate-[dash_2s_linear_infinite]" d="M 60 300 C 250 280, 250 180, 360 180" fill="none" stroke-dasharray="5,5" stroke-width="2" />
            </svg>

            <svg class="absolute inset-0 w-full h-full z-10 pointer-events-none" xmlns="http://www.w3.org/2000/svg">
                <path d="M 440 180 C 550 180, 550 50, 740 50" fill="none" stroke=move || if active_flow.get() == 0 { "#e56a4a" } else { "rgb(75, 85, 99)" } stroke-width=move || if active_flow.get() == 0 { "3" } else { "2" } class=move || if active_flow.get() == 0 { "animate-pulse" } else { "" } />
                <path d="M 440 180 C 550 180, 550 130, 740 130" fill="none" stroke=move || if active_flow.get() == 1 { "#e56a4a" } else { "rgb(75, 85, 99)" } stroke-width=move || if active_flow.get() == 1 { "3" } else { "2" } class=move || if active_flow.get() == 1 { "animate-pulse" } else { "" } />
                <path d="M 440 180 C 550 180, 550 230, 740 230" fill="none" stroke=move || if active_flow.get() == 2 { "#e56a4a" } else { "rgb(75, 85, 99)" } stroke-width=move || if active_flow.get() == 2 { "3" } else { "2" } class=move || if active_flow.get() == 2 { "animate-pulse" } else { "" } />
                <path d="M 440 180 C 550 180, 550 310, 740 310" fill="none" stroke=move || if active_flow.get() == 3 { "#e56a4a" } else { "rgb(75, 85, 99)" } stroke-width=move || if active_flow.get() == 3 { "3" } else { "2" } class=move || if active_flow.get() == 3 { "animate-pulse" } else { "" } />
            </svg>

            <div class="absolute right-0 top-0 bottom-0 flex flex-col justify-between py-6">
                {PROVIDERS.iter().enumerate().map(|(idx, provider)| {
                    let class = move || {
                        let mut class = format!(
                            "px-4 py-2 rounded-lg {} {} flex items-center justify-center font-bold text-xs shadow-lg hover:scale-110 transition-all cursor-help min-w-[140px]",
                            provider.color, provider.text_color
                        );
                        if active_flow.get() == idx {
                            class.push_str(" ring-4 ring-[#e56a4a]/50 scale-110");
                        }
                        class
                    };
                    view! {
                        <div class=class title=provider.name>
                            {provider.name}
                        </div>
                    }
                }).collect::<Vec<_>>()}
            </div>

            <div class="md:hidden mt-8 w-full p-4 rounded-lg bg-[#262626] border border-[#3a3a3a]">
                <p class="text-sm text-center text-white/60">"Interactive diagram visible on desktop"</p>
            </div>
        </div>
    }
}

#[component]
fn HowItWorks() -> impl IntoView {
    view! {
        <section class="py-24 border-y border-[#3a3a3a] bg-[#262626]/30" id="how-it-works">
            <div class="max-w-7xl mx-auto px-6">
                <div class="mb-16">
                    <h2 class="text-3xl md:text-4xl font-bold mb-4">"How 9Router Works"</h2>
                    <p class="text-white/60 max-w-xl text-lg">
                        "Data flows seamlessly from your application through our intelligent routing layer to the best provider for the job."
                    </p>
                </div>

                <div class="grid grid-cols-1 md:grid-cols-3 gap-8 relative">
                    <div class="hidden md:block absolute top-12 left-[16%] right-[16%] h-[2px] bg-linear-to-r from-gray-700 via-[#e56a4a] to-gray-700 -z-10" />

                    <div class="flex flex-col gap-6 relative group">
                        <div class="w-24 h-24 rounded-2xl bg-[#1a1a1a] border border-[#3a3a3a] flex items-center justify-center shadow-xl group-hover:border-gray-500 transition-colors z-10 mx-auto md:mx-0">
                            <span class="material-symbols-outlined text-4xl text-white/70">"terminal"</span>
                        </div>
                        <div>
                            <h3 class="text-xl font-bold mb-2">"1. CLI & SDKs"</h3>
                            <p class="text-sm text-white/60">
                                "Your requests start from your favorite tools or our unified SDK. Just change the base URL."
                            </p>
                        </div>
                    </div>

                    <div class="flex flex-col gap-6 relative group md:items-center md:text-center">
                        <div class="w-24 h-24 rounded-2xl bg-[#1a1a1a] border-2 border-[#e56a4a] flex items-center justify-center shadow-[var(--shadow-soft)] z-10 mx-auto">
                            <span class="material-symbols-outlined text-4xl text-[#e56a4a] animate-pulse">"hub"</span>
                        </div>
                        <div>
                            <h3 class="text-xl font-bold mb-2 text-[#e56a4a]">"2. 9Router Hub"</h3>
                            <p class="text-sm text-white/60">
                                "Our engine analyzes the prompt, checks provider health, and routes for lowest latency or cost."
                            </p>
                        </div>
                    </div>

                    <div class="flex flex-col gap-6 relative group md:items-end md:text-right">
                        <div class="w-24 h-24 rounded-2xl bg-[#1a1a1a] border border-[#3a3a3a] flex items-center justify-center shadow-xl group-hover:border-gray-500 transition-colors z-10 mx-auto md:mx-0">
                            <div class="grid grid-cols-2 gap-2">
                                <div class="w-6 h-6 rounded bg-white/10" />
                                <div class="w-6 h-6 rounded bg-white/10" />
                                <div class="w-6 h-6 rounded bg-white/10" />
                                <div class="w-6 h-6 rounded bg-white/10" />
                            </div>
                        </div>
                        <div>
                            <h3 class="text-xl font-bold mb-2">"3. AI Providers"</h3>
                            <p class="text-sm text-white/60">
                                "The request is fulfilled by OpenAI, Anthropic, Gemini, or others instantly."
                            </p>
                        </div>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
fn GetStarted() -> impl IntoView {
    // ponytail: copy npx asal memakai useCopyToClipboard; static preview -> no-op, teks "Copy" tetap.

    view! {
        <section class="py-24 px-6 bg-[#1a1a1a]">
            <div class="max-w-7xl mx-auto">
                <div class="flex flex-col lg:flex-row gap-16 items-start">
                    <div class="flex-1">
                        <h2 class="text-3xl md:text-4xl font-bold mb-6">"Get Started in 30 Seconds"</h2>
                        <p class="text-white/60 text-lg mb-8">
                            "Install 9Router, configure your providers via web dashboard, and start routing AI requests."
                        </p>

                        <div class="flex flex-col gap-6">
                            <div class="flex gap-4">
                                <div class="flex-none w-8 h-8 rounded-full bg-[#e56a4a]/20 text-[#e56a4a] flex items-center justify-center font-bold">"1"</div>
                                <div>
                                    <h4 class="font-bold text-lg">"Install 9Router"</h4>
                                    <p class="text-sm text-white/50 mt-1">"Run npx command to start the server instantly"</p>
                                </div>
                            </div>

                            <div class="flex gap-4">
                                <div class="flex-none w-8 h-8 rounded-full bg-[#e56a4a]/20 text-[#e56a4a] flex items-center justify-center font-bold">"2"</div>
                                <div>
                                    <h4 class="font-bold text-lg">"Open Dashboard"</h4>
                                    <p class="text-sm text-white/50 mt-1">"Configure providers and API keys via web interface"</p>
                                </div>
                            </div>

                            <div class="flex gap-4">
                                <div class="flex-none w-8 h-8 rounded-full bg-[#e56a4a]/20 text-[#e56a4a] flex items-center justify-center font-bold">"3"</div>
                                <div>
                                    <h4 class="font-bold text-lg">"Route Requests"</h4>
                                    <p class="text-sm text-white/50 mt-1">"Point your CLI tools to http://localhost:20128"</p>
                                </div>
                            </div>
                        </div>
                    </div>

                    <div class="flex-1 w-full">
                        <div class="rounded-xl overflow-hidden bg-[#1e1e1e] border border-[#3a3a3a] shadow-2xl">
                            <div class="flex items-center gap-2 px-4 py-3 bg-[#252526] border-b border-gray-700">
                                <div class="w-3 h-3 rounded-full bg-red-500" />
                                <div class="w-3 h-3 rounded-full bg-yellow-500" />
                                <div class="w-3 h-3 rounded-full bg-green-500" />
                                <div class="ml-2 text-xs text-white/50 font-mono">"terminal"</div>
                            </div>

                            <div class="p-6 font-mono text-sm leading-relaxed overflow-x-auto">
                                <div class="flex items-center gap-2 mb-4 group cursor-pointer" on:click=move |_| {}>
                                    <span class="text-green-400">"$"</span>
                                    <span class="text-white">"npx 9router"</span>
                                    <span class="ml-auto text-white/50 text-xs opacity-0 group-hover:opacity-100">"Copy"</span>
                                </div>

                                <div class="text-white/60 mb-6">
                                    <span class="text-[#e56a4a]">" > "</span>
                                    "Starting 9Router..."
                                    <br />
                                    <span class="text-[#e56a4a]">" > "</span>
                                    "Server running on "
                                    <span class="text-blue-400">"http://localhost:20128"</span>
                                    <br />
                                    <span class="text-[#e56a4a]">" > "</span>
                                    "Dashboard: "
                                    <span class="text-blue-400">"http://localhost:20128/dashboard"</span>
                                    <br />
                                    <span class="text-green-400">" > "</span>
                                    "Ready to route! ✓"
                                </div>

                                <div class="text-xs text-white/50 mb-2 border-t border-gray-700 pt-4">
                                    "📝 Configure providers in dashboard or use environment variables"
                                </div>

                                <div class="text-white/60 text-xs">
                                    <span class="text-purple-400">"Data Location:"</span>
                                    <br />
                                    <span class="text-white/50">"  macOS/Linux:"</span>
                                    " ~/.9router/db/data.sqlite"
                                    <br />
                                    <span class="text-white/50">"  Windows:"</span>
                                    " %APPDATA%/9router/db/data.sqlite"
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
fn Footer() -> impl IntoView {
    // ponytail: tahun asal new Date().getFullYear(); static preview memakai 2026.
    let year = 2026;

    view! {
        <footer class="border-t border-[#3a3a3a] bg-[#1a1a1a] pt-16 pb-8 px-6">
            <div class="max-w-7xl mx-auto">
                <div class="grid grid-cols-2 md:grid-cols-4 lg:grid-cols-5 gap-8 mb-16">
                    <div class="col-span-2 lg:col-span-2">
                        <div class="flex items-center gap-3 mb-6">
                            <div class="size-6 rounded bg-[#e56a4a] flex items-center justify-center text-white">
                                <span class="material-symbols-outlined text-[16px]">"hub"</span>
                            </div>
                            <h3 class="text-white text-lg font-bold">"9Router"</h3>
                        </div>
                        <p class="text-white/50 text-sm max-w-xs mb-6">
                            "The unified endpoint for AI generation. Connect, route, and manage your AI providers with ease."
                        </p>
                        <div class="flex gap-4">
                            <a class="text-white/60 hover:text-white transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">
                                <span class="material-symbols-outlined">"code"</span>
                            </a>
                        </div>
                    </div>

                    <div class="flex flex-col gap-4">
                        <h4 class="font-bold text-white">"Product"</h4>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="#features">"Features"</a>
                        // ponytail: asal href /dashboard; static preview -> no-op.
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="#" on:click=move |ev: leptos::ev::MouseEvent| ev.prevent_default()>"Dashboard"</a>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">"Changelog"</a>
                    </div>

                    <div class="flex flex-col gap-4">
                        <h4 class="font-bold text-white">"Resources"</h4>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="https://github.com/decolua/9router#readme" target="_blank" rel="noopener noreferrer">"Documentation"</a>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">"GitHub"</a>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="https://www.npmjs.com/package/9router" target="_blank" rel="noopener noreferrer">"NPM"</a>
                    </div>

                    <div class="flex flex-col gap-4">
                        <h4 class="font-bold text-white">"Legal"</h4>
                        <a class="text-white/60 hover:text-[#e56a4a] text-sm transition-colors" href="https://github.com/decolua/9router/blob/main/LICENSE" target="_blank" rel="noopener noreferrer">"MIT License"</a>
                    </div>
                </div>

                <div class="border-t border-[#3a3a3a] pt-8 flex flex-col md:flex-row justify-between items-center gap-4">
                    <p class="text-gray-600 text-sm">{format!("© {} 9Router. All rights reserved.", year)}</p>
                    <div class="flex gap-6">
                        <a class="text-gray-600 hover:text-white text-sm transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">"GitHub"</a>
                        <a class="text-gray-600 hover:text-white text-sm transition-colors" href="https://www.npmjs.com/package/9router" target="_blank" rel="noopener noreferrer">"NPM"</a>
                    </div>
                </div>
            </div>
        </footer>
    }
}

#[component]
pub fn LandingPage() -> impl IntoView {
    view! {
        <div class="relative text-white font-sans overflow-x-hidden antialiased selection:bg-[#e56a4a] selection:text-white">
            <style>{LANDING_KEYFRAMES}</style>

            <div class="fixed inset-0 z-0 overflow-hidden pointer-events-none bg-[#1a1a1a]">
                <div class="absolute inset-0 opacity-[0.06]" style=GRID_STYLE />
                <div class="absolute top-0 left-1/4 w-[700px] h-[700px] bg-[#e56a4a]/12 rounded-full blur-[130px] animate-blob" />
                <div class="absolute top-1/3 right-1/4 w-[600px] h-[600px] bg-purple-500/10 rounded-full blur-[130px] animate-blob" style="animation-delay: 2s; animation-duration: 22s" />
                <div class="absolute bottom-0 left-1/2 w-[650px] h-[650px] bg-blue-500/8 rounded-full blur-[130px] animate-blob" style="animation-delay: 4s; animation-duration: 25s" />
                <div class="absolute inset-0" style=VIGNETTE_STYLE />
            </div>

            <div class="relative z-10">
                <Navigation />

                <main>
                    <div class="relative">
                        <HeroSection />
                        <div class="flex justify-center pb-20">
                            <FlowAnimation />
                        </div>
                    </div>

                    <GetStarted />
                    <HowItWorks />
                    <Features />

                    <section class="py-32 px-6 relative overflow-hidden">
                        <div class="absolute inset-0 bg-linear-to-t from-[#e56a4a]/5 to-transparent pointer-events-none" />
                        <div class="max-w-4xl mx-auto text-center relative z-10">
                            <h2 class="text-4xl md:text-5xl font-semibold mb-6">"Ready to Simplify Your AI Infrastructure?"</h2>
                            <p class="text-xl text-white/60 mb-10 max-w-2xl mx-auto">
                                "Join developers who are streamlining their AI integrations with 9Router. Open source and free to start."
                            </p>
                            <div class="flex flex-col sm:flex-row items-center justify-center gap-4">
                                // ponytail: asal router.push('/dashboard'); static preview -> disabled no-op.
                                // ponytail: asal window.open GitHub readme; static preview -> tautan eksternal dipertahankan.
                                <button
                                    disabled
                                    class="w-full sm:w-auto h-14 px-10 rounded-lg bg-[#e56a4a] hover:bg-[#c24a2f] text-white text-lg font-bold transition-all shadow-[var(--shadow-soft)]"
                                >
                                    "Start Free"
                                </button>
                                <a
                                    href="https://github.com/decolua/9router#readme"
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    class="w-full sm:w-auto h-14 px-10 rounded-lg border border-[#3a3a3a] hover:bg-[#262626] text-white text-lg font-bold transition-all"
                                >
                                    "Read Documentation"
                                </a>
                            </div>
                        </div>
                    </section>
                </main>

                <Footer />
            </div>
        </div>
    }
}
