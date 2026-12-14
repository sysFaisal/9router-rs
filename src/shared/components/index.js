// ponytail: barrel Vue mengikuti asal 9router src/shared/components/index.js; semua komponen kini .vue di disk -> re-export default dari file .vue yang benar.
// Named export asal yang sengaja TIDAK dibuat: Spinner/PageLoading/Skeleton/CardSkeleton dari Loading (Loading.vue hanya default export; varian asal menjadi prop type) dan ThemeProvider named (ThemeProvider.vue adalah SFC default -> di-re-export sebagai default as ThemeProvider). ConfirmModal asal adalah named export dari Modal.js; di repo ini file sendiri ConfirmModal.vue.
// Import pemakai boleh lewat barrel ini atau path langsung "@/shared/components/Nama.vue".
export { default as Button } from "./Button.vue";
export { default as Input } from "./Input.vue";
export { default as Select } from "./Select.vue";
export { default as Card } from "./Card.vue";
export { default as Modal } from "./Modal.vue";
export { default as ConfirmModal } from "./ConfirmModal.vue";
export { default as Loading } from "./Loading.vue";
export { default as Avatar } from "./Avatar.vue";
export { default as Badge } from "./Badge.vue";
export { default as Toggle } from "./Toggle.vue";
export { default as ThemeToggle } from "./ThemeToggle.vue";
export { default as ThemeProvider } from "./ThemeProvider.vue";
export { default as Sidebar } from "./Sidebar.vue";
export { default as Header } from "./Header.vue";
export { default as Footer } from "./Footer.vue";
export { default as OAuthModal } from "./OAuthModal.vue";
export { default as ModelSelectModal } from "./ModelSelectModal.vue";
export { default as ManualConfigModal } from "./ManualConfigModal.vue";
export { default as ComboFormModal } from "./ComboFormModal.vue";
export { default as McpMarketplaceModal } from "./McpMarketplaceModal.vue";
export { default as LanguageSwitcher } from "./LanguageSwitcher.vue";
export { default as NineRemoteButton } from "./NineRemoteButton.vue";
export { default as HeaderMenu } from "./HeaderMenu.vue";
export { default as ChangelogModal } from "./ChangelogModal.vue";
export { default as RequestLogger } from "./RequestLogger.vue";
export { default as KiroAuthModal } from "./KiroAuthModal.vue";
export { default as KiroOAuthWrapper } from "./KiroOAuthWrapper.vue";
export { default as KiroSocialOAuthModal } from "./KiroSocialOAuthModal.vue";
export { default as CursorAuthModal } from "./CursorAuthModal.vue";
export { default as ZedAuthModal } from "./ZedAuthModal.vue";
export { default as XiaomiMimoAuthModal } from "./XiaomiMimoAuthModal.vue";
export { default as IFlowCookieModal } from "./IFlowCookieModal.vue";
export { default as GitLabAuthModal } from "./GitLabAuthModal.vue";
export { default as EditConnectionModal } from "./EditConnectionModal.vue";
export { default as AddCustomEmbeddingModal } from "./AddCustomEmbeddingModal.vue";
export { default as NoAuthProxyCard } from "./NoAuthProxyCard.vue";
export { default as SegmentedControl } from "./SegmentedControl.vue";
export { default as Tooltip } from "./Tooltip.vue";
export { default as ProviderInfoCard } from "./ProviderInfoCard.vue";
export { default as CapacityBadges } from "./CapacityBadges.vue";
export { default as SmartPolicyModal } from "./SmartPolicyModal.vue";
export { default as DonateModal } from "./DonateModal.vue";
export { default as Drawer } from "./Drawer.vue";
export { default as HeaderLanguage } from "./HeaderLanguage.vue";
export { default as NineRemotePromoModal } from "./NineRemotePromoModal.vue";
export { default as Pagination } from "./Pagination.vue";
export { default as PricingModal } from "./PricingModal.vue";
export { default as ProviderIcon } from "./ProviderIcon.vue";
export { default as UsageStats } from "./UsageStats.vue";
export { default as AzureDeploymentPoolFields } from "./AzureDeploymentPoolFields.vue";

// Layouts
export * from "./layouts/index.js";
