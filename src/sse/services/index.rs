//! Tree root SSE services (Gateway Fase 3). Dideklarasikan koordinator di
//! src/main.rs sebagai `pub mod sse_services`.
//! File lain di folder ini (antigravityQuota, backgroundTokenRefresh,
//! claudeQuotaRecovery, codexQuotaRecovery, keyAccess, systemoneRouter,
//! tokenRefresh) masih stub Fase 0 dan belum terdaftar di tree ini.

#[path = "auth.rs"]
pub mod auth;
#[path = "model.rs"]
pub mod model;
