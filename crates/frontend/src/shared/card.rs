// ponytail: port 1:1 dari src/shared/components/Card.vue. Slot `action` Vue dipetakan ke prop `action: Option<ViewFnOnce>`; subkomponen Section/Row/ListItem asal dipakai Fase 6 sebagai preset class di bawah.
use leptos::prelude::*;

/// Preset class untuk bagian dalam Card (setara `cardSectionClass` di Card.vue).
pub const CARD_SECTION_CLASS: &str = "p-4 rounded-[14px] lg-inset";
/// Preset class untuk baris dalam Card (setara `cardRowClass` di Card.vue).
pub const CARD_ROW_CLASS: &str = "p-3 -mx-3 px-3 transition-colors border-b border-border-subtle last:border-b-0 hover:bg-white/35 dark:hover:bg-white/5 rounded-[10px]";
/// Preset class untuk item list dalam Card (setara `cardListItemClass` di Card.vue).
pub const CARD_LIST_ITEM_CLASS: &str = "group flex items-center justify-between p-3 -mx-3 px-3 border-b border-border-subtle last:border-b-0 hover:bg-white/35 dark:hover:bg-white/5 transition-colors rounded-[10px]";

/// Ukuran padding Card, setara peta `paddings` di Card.vue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardPadding {
    None,
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl CardPadding {
    fn class(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Xs => "p-3",
            Self::Sm => "p-4",
            Self::Md => "p-6",
            Self::Lg => "p-8",
        }
    }
}

/// Port Card.vue: permukaan kartu dengan header opsional (ikon + judul + subtitle + slot aksi).
///
/// Slot `action` (setara `<slot name="action">` Vue) ditulis sebagai closure view:
///
/// ```ignore
/// <Card title="Judul" action=move || view! { <span>"Aksi"</span> }>
///     "Isi"
/// </Card>
/// ```
#[component]
pub fn Card(
    /// Judul header.
    #[prop(optional, into)]
    title: Option<String>,
    /// Subjudul di bawah judul.
    #[prop(optional, into)]
    subtitle: Option<String>,
    /// Nama ikon Material Symbols di lingkaran header.
    #[prop(optional, into)]
    icon: Option<String>,
    /// Ukuran padding konten.
    #[prop(default = CardPadding::Md)]
    padding: CardPadding,
    /// Tambahkan gaya interaktif hover.
    #[prop(default = false)]
    hover: bool,
    /// Tambahkan gaya elevated.
    #[prop(default = false)]
    elev: bool,
    /// Kelas Tailwind tambahan.
    #[prop(optional, into)]
    class: Option<String>,
    /// Slot aksi di kanan header. Default: tidak ada slot.
    #[prop(optional, into)]
    action: Option<ViewFnOnce>,
    /// Isi kartu.
    children: Children,
) -> impl IntoView {
    let class = format!(
        "lg-surface rounded-[18px]{}{}{}{}",
        if elev { " lg-elevated" } else { "" },
        if hover {
            " lg-interactive cursor-pointer"
        } else {
            ""
        },
        match padding.class() {
            "" => String::new(),
            c => format!(" {c}"),
        },
        class
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default(),
    );
    let action_view = action.map(|a| a.run());
    let header = (title.is_some() || action_view.is_some()).then(|| {
        view! {
            <div class="flex items-center justify-between mb-4">
                <div class="flex items-center gap-3">
                    {icon.map(|name| {
                        view! {
                            <div class="p-2 rounded-full lg-inset text-text-muted">
                                <span class="material-symbols-outlined text-[20px]">{name}</span>
                            </div>
                        }
                    })}
                    <div>
                        {title.map(|t| {
                            view! { <h3 class="text-text-main font-semibold">{t}</h3> }
                        })}
                        {subtitle.map(|s| {
                            view! { <p class="text-sm text-text-muted">{s}</p> }
                        })}
                    </div>
                </div>
                {action_view}
            </div>
        }
    });

    view! {
        <div class=class>
            {header}
            {children()}
        </div>
    }
}
