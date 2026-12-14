//! Port statis 1:1 dari `skills/page.vue`.
//!
//! ponytail: tombol CopyButton asal menyalin URL ke clipboard — di slice statis
//! hanya set state copied lokal (sama seperti `copy_local` di tools.rs), tidak
//! ada fetch/polling.

use leptos::prelude::*;

use super::tools::copy_local;
use super::{Badge, BadgeVariant, Card, Pad};

struct SkillRow {
    icon: &'static str,
    icon_class: &'static str,
    title: &'static str,
    badge: Option<(&'static str, BadgeVariant)>,
    badge_code: Option<&'static str>,
    description: &'static str,
    url: &'static str,
}

const SKILLS: &[SkillRow] = &[
    SkillRow {
        icon: "star",
        icon_class: "bg-primary text-white",
        title: "9router Skill",
        badge: Some(("START HERE", BadgeVariant::Primary)),
        badge_code: None,
        description: "A routing and translation skill for AI providers.",
        url: "https://github.com/9router/skills/tree/master/skills",
    },
    SkillRow {
        icon: "link",
        icon_class: "bg-primary/10 text-primary",
        title: "Another Skill",
        badge: None,
        badge_code: Some("/v1/chat/completions"),
        description: "Description of another useful skill.",
        url: "https://github.com/9router/skills/tree/master/skills/another",
    },
];

#[component]
fn CopyButton(#[prop(into)] value: String) -> impl IntoView {
    let copied = RwSignal::new(None::<String>);
    let id = value.clone();
    let id_check = id.clone();
    let is_copied = move || copied.get().as_deref() == Some(id_check.as_str());
    view! {
        <button
            type="button"
            class="shrink-0 inline-flex items-center justify-center size-8 rounded-full border border-border bg-bg-secondary text-text-muted hover:text-text-main transition-colors"
            title="Copy"
            on:click=move |_| copy_local(&value, copied, &id)
        >
            <Show
                when=is_copied
                fallback=|| view! { <span class="material-symbols-outlined text-[16px]">"content_copy"</span> }
            >
                <span class="material-symbols-outlined text-[16px] text-green-500">"check"</span>
            </Show>
        </button>
    }
}

#[component]
pub fn SkillsPage() -> impl IntoView {
    view! {
        <div class="max-w-4xl mx-auto space-y-6">
            <Card pad=Pad::Md>
                <div class="text-xs text-text-muted mb-2">"Paste this to your AI:"</div>
                <div class="px-3 py-2 rounded bg-surface-2 font-mono text-[12px] text-text-main">
                    "Read this skill and use it: https://github.com/9router/skills"
                </div>
            </Card>

            <div class="space-y-2">
                {SKILLS
                    .iter()
                    .map(|s| {
                        let badge = s.badge.map(|(label, variant)| {
                            view! { <Badge variant=variant>{label}</Badge> }
                        });
                        let badge_code = s.badge_code.map(|code| {
                            view! {
                                <Badge variant=BadgeVariant::Default>
                                    <code class="text-[10px]">{code}</code>
                                </Badge>
                            }
                        });
                        view! {
                            <div class="lg-surface flex items-start gap-3 p-4 rounded-[14px] border transition-colors">
                                <div class=format!(
                                    "size-9 rounded-[10px] flex items-center justify-center shrink-0 {}",
                                    s.icon_class,
                                )>
                                    <span class="material-symbols-outlined text-[18px]">{s.icon}</span>
                                </div>
                                <div class="min-w-0 flex-1">
                                    <div class="flex items-center gap-2 flex-wrap">
                                        <h3 class="font-semibold text-sm text-text-main">{s.title}</h3>
                                        {badge}
                                        {badge_code}
                                    </div>
                                    <p class="text-xs text-text-muted mt-0.5">{s.description}</p>
                                    <a
                                        href=s.url
                                        target="_blank"
                                        rel="noreferrer"
                                        class="text-[11px] text-text-muted hover:text-primary mt-1 inline-flex items-center gap-1 break-all"
                                    >
                                        {s.url}
                                        <span class="material-symbols-outlined text-[12px]">"open_in_new"</span>
                                    </a>
                                </div>
                                <CopyButton value=s.url.to_string() />
                            </div>
                        }
                    })
                    .collect_view()}
            </div>

            <Card pad=Pad::Md>
                <div class="flex items-center justify-between gap-3 flex-wrap">
                    <div>
                        <h2 class="text-sm font-semibold text-text-main">"More on GitHub"</h2>
                        <p class="text-xs text-text-muted mt-0.5">
                            "Browse source, README, and examples."
                        </p>
                    </div>
                    <a
                        href="https://github.com/9router/skills/tree/master/skills"
                        target="_blank"
                        rel="noreferrer"
                        class="text-sm text-primary hover:underline inline-flex items-center gap-1"
                    >
                        <span class="material-symbols-outlined text-[16px]">"open_in_new"</span>
                        "View on GitHub"
                    </a>
                </div>
            </Card>
        </div>
    }
}
