// ponytail: port dari src/shared/components/Tooltip.vue. Teleport + posisi fixed terhitung Vue diganti bubble CSS murni (`group-hover`) dengan class/style yang sama persis — tanpa timer, tanpa pengukuran DOM, tanpa teleport. Delay 500ms asal dilewati (bubble tampil segera saat hover/fokus). Tanpa teks, anak dirender polos tanpa bubble.
use leptos::prelude::*;

/// Posisi bubble Tooltip, setara prop `position` di Tooltip.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipPosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl TooltipPosition {
    fn bubble_class(self) -> &'static str {
        match self {
            Self::Top => "bottom-full left-1/2 mb-1.5 -translate-x-1/2",
            Self::Bottom => "top-full left-1/2 mt-1.5 -translate-x-1/2",
            Self::Left => "right-full top-1/2 mr-1.5 -translate-y-1/2",
            Self::Right => "left-full top-1/2 ml-1.5 -translate-y-1/2",
        }
    }
}

/// Port Tooltip.vue: pembungkus `relative inline-flex` dengan bubble `role="tooltip"`.
///
/// Bubble tampil saat hover/fokus grup (`group-hover`/`group-focus-within`) di tangan
/// CSS; teks diambil dari prop `text`. `color` menjadi `background-color` inline
/// (default Vue: `bg-neutral-900/85`).
#[component]
pub fn Tooltip(
    /// Teks tooltip. Kosong/absen = tanpa bubble.
    #[prop(optional, into)]
    text: Option<String>,
    /// Posisi bubble relatif terhadap anak.
    #[prop(default = TooltipPosition::Top)]
    position: TooltipPosition,
    /// Warna latar bubble (CSS `background-color`); absen memakai `bg-neutral-900/85`.
    #[prop(optional, into)]
    color: Option<String>,
    /// Isi yang dibungkus (slot default Vue).
    children: Children,
) -> impl IntoView {
    let bubble = text.map(|text| {
        let style = color
            .as_deref()
            .map(|c| format!("background-color:{c}"))
            .unwrap_or_default();
        let bg = if color.is_some() { "" } else { "bg-neutral-900/85 " };
        view! {
            <span
                role="tooltip"
                class=format!(
                    "pointer-events-none absolute z-50 w-max max-w-56 rounded-[10px] border border-white/15 px-2.5 py-1.5 text-[11px] leading-snug text-white whitespace-normal backdrop-blur-xl shadow-[0_10px_30px_-10px_rgba(0,0,0,0.55)] lg-materialize opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity {bg}{}",
                    position.bubble_class(),
                )
                style=style
            >
                {text}
            </span>
        }
    });

    view! {
        <span class="relative inline-flex group">
            {children()}
            {bubble}
        </span>
    }
}
