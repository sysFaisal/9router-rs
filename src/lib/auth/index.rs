//! Area tree pintu masuk auth (pola modul tree koordinator).
//!
//! Coordinator wiring: daftarkan SATU mod ini di src/main.rs, mis.
//! `#[path = "lib/auth/index.rs"] pub mod auth;` — dan hapus lima deklarasi
//! stub flat `stub_lib_auth_*` untuk file di folder ini (dashboardSession,
//! loginLimiter, oidc, saml, trustedPeer). File di luar area ini TIDAK
//! diubah oleh Agent B; registrasi `mod auth` di main.rs adalah tugas
//! koordinator (lihat laporan worker_done).
//!
//! Referensi internal semua memakai path tree `crate::auth::...` dan
//! `super::...` relatif terhadap deklarasi di sini.

#[path = "dashboardSession.rs"]
pub mod dashboardSession;
#[path = "loginLimiter.rs"]
pub mod loginLimiter;
#[path = "oidc.rs"]
pub mod oidc;
#[path = "saml.rs"]
pub mod saml;
#[path = "trustedPeer.rs"]
pub mod trustedPeer;

pub fn module_name() -> &'static str {
    "src/lib/auth/index.js (area tree root — declared by coordinator in main.rs)"
}
