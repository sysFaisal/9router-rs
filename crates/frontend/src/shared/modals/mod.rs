// ponytail: port shared modals besar Vue (`src/shared/components/*.vue`) ke Leptos mode statis. Urutan dekat sumber asalnya: OAuth/Kiro, ModelSelect, EditConnection, ComboForm (+ AddCustomEmbedding), lalu modals konten (Changelog/Donate/Pricing/SmartPolicy/Mcp/ManualConfig). Require `pub mod shared;` + `pub mod modals;` di `lib.rs`/`shared/mod.rs` dari koordinator (di luar scope tugas ini).
pub mod combo_form_modal;
pub mod content_modals;
pub mod edit_connection_modal;
pub mod kiro;
pub mod model_select_modal;
pub mod oauth_modal;

pub use combo_form_modal::{AddCustomEmbeddingModal, ComboFormModal, ComboFormSave};
pub use content_modals::{
    ChangelogModal, DonateChannel, DonateModal, ManualConfigEntry, ManualConfigModal,
    McpMarketplaceAdd, McpMarketplaceModal, McpServerPreview, PricingData, PricingField,
    PricingModal, SmartPolicyModal, SmartPolicySave,
};
pub use edit_connection_modal::{ConnectionPreview, EditConnectionModal, ProviderRegion};
pub use kiro::{KiroAuthModal, KiroIdcConfig, KiroMethod, KiroOAuthWrapper, KiroSocialOAuthModal};
pub use model_select_modal::{
    ComboPreview, ModelPreview, ModelSelectModal, ProviderGroup, SelectableConnection,
};
pub use oauth_modal::{OAuthDeviceData, OAuthModal, PasteTokenInfo, ProviderInfo};
