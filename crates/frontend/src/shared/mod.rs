// ponytail: port shared primitives Vue (`src/shared/components/*.vue`) ke Leptos. Dipakai koordinator via `pub mod shared;` di `lib.rs` (tidak diubah di tugas ini).

pub mod auth_modals;
pub mod avatar;
pub mod badge;
pub mod button;
pub mod capacity_badges;
pub mod card;
pub mod confirm_modal;
pub mod drawer;
pub mod input;
pub mod loading;
pub mod header_parts;
pub mod misc;
pub mod modal;
pub mod modals;
pub mod pagination;
pub mod provider_icon;
pub mod segmented_control;
pub mod select;
pub mod theme_toggle;
pub mod toggle;
pub mod tooltip;

pub use badge::{Badge, BadgeSize, BadgeVariant};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{Card, CardPadding, CARD_LIST_ITEM_CLASS, CARD_ROW_CLASS, CARD_SECTION_CLASS};
pub use input::Input;
pub use loading::{Loading, LoadingSize, LoadingType};
pub use modal::{Modal, ModalSize};
pub use provider_icon::ProviderIcon;
pub use toggle::{Toggle, ToggleSize};
