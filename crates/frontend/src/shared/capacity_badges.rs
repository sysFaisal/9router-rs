// ponytail: port 1:1 dari src/shared/components/CapacityBadges.vue. Tooltip shared (file L2 ini) dipakai untuk label; CAPACITY_META lokal (vision/reasoning). `caps` Vue berupa objek opsional — di sini dua flag bool mengikuti `caps_badges(vision, reasoning)` helper dashboard L6; ganti ke objek caps bila caller membutuhkan mapping status lebih.
use leptos::prelude::*;

use super::tooltip::Tooltip;

fn capacity_badge(
    icon: &'static str,
    label: &'static str,
    desc: &'static str,
    color: &'static str,
    color_override: &Option<String>,
    size: u32,
) -> impl IntoView {
    let color = color_override.as_deref().unwrap_or(color).to_string();
    view! {
        <Tooltip text=format!("{label} — {desc}") position=super::tooltip::TooltipPosition::Top>
            <span
                class=format!("material-symbols-outlined leading-none cursor-help {color}")
                style=format!("font-size:{size}px")
            >
                {icon.to_string()}
            </span>
        </Tooltip>
    }
}

/// Port CapacityBadges.vue: ikon kapasitas aktif (vision/reasoning) dengan Tooltip label.
///
/// Hanya ikon untuk kapasitas berstatus true yang dirender; tanpa kapasitas aktif
/// komponen tidak menampilkan apa pun.
#[component]
pub fn CapacityBadges(
    /// Model mendukung input gambar (ikon `visibility`).
    #[prop(default = false)]
    vision: bool,
    /// Model mendukung reasoning/thinking (ikon `neurology`).
    #[prop(default = false)]
    reasoning: bool,
    /// Kelas Tailwind tambahan untuk pembungkus luar.
    #[prop(optional, into)]
    class: Option<String>,
    /// Warna ikon pengganti (CSS `color` class Tailwind, mis. `text-purple-500`); absen memakai warna per kapasitas.
    #[prop(optional, into)]
    color_override: Option<String>,
    /// Ukuran font ikon dalam piksel.
    #[prop(default = 16)]
    size: u32,
) -> impl IntoView {
    const VISION: (&str, &str, &str, &str) = (
        "visibility",
        "Vision",
        "Supports image input",
        "text-blue-500",
    );
    const REASONING: (&str, &str, &str, &str) = (
        "neurology",
        "Reasoning",
        "Supports reasoning / thinking",
        "text-amber-500",
    );

    let has_active = vision || reasoning;
    let vision_view = vision.then(|| {
        capacity_badge(
            VISION.0,
            VISION.1,
            VISION.2,
            VISION.3,
            &color_override,
            size,
        )
    });
    let reasoning_view = reasoning.then(|| {
        capacity_badge(
            REASONING.0,
            REASONING.1,
            REASONING.2,
            REASONING.3,
            &color_override,
            size,
        )
    });

    has_active.then(|| {
        view! {
            <span class=format!(
                "inline-flex items-center gap-0.5{}",
                class
                    .as_deref()
                    .map(|c| format!(" {c}"))
                    .unwrap_or_default(),
            )>
                {vision_view}
                {reasoning_view}
            </span>
        }
    })
}
