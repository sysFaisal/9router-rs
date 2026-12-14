//! Port dari 9router `open-sse/config/mediaConfig.js` (27 baris asal).
//!
//! Mapping nama JS->Rust:
//! - `MAX_IMAGE_BYTES` -> [`MAX_IMAGE_BYTES`] (nilai JS: `10 * 1024 * 1024`).
//! - `FETCH_TIMEOUT_MS` -> [`FETCH_TIMEOUT_MS`] (`10000`).
//! - `IMAGE_SIGNATURES` -> [`IMAGE_SIGNATURES`] (entri `{ sig, offset, mime,
//!   verifyWebp? }`; urutan dan nilai sama persis dengan asal).
//! - `BLOCKED_HOSTS` -> [`BLOCKED_HOSTS`] (host dalam huruf kecil; cocok 1:1
//!   dengan asal — JS `Set` menjadi slice statis `&[&str]`).
//!
//! `verifyWebp` JS hanya ada pada entri WEBP (`verify_webp: true`); entri lain
//! adalah `false` (padanan field absen di JS, yang bermakna falsy).

/// Satu entri `IMAGE_SIGNATURES` asal: `{ sig, offset, mime, verifyWebp? }`.
#[derive(Debug, Clone, Copy)]
pub struct ImageSignature {
    /// `sig` — magic bytes yang dicocokkan.
    pub sig: &'static [u8],
    /// `offset` — posisi sig di buffer (0 kecuali container).
    pub offset: usize,
    /// `mime` — mime type hasil deteksi.
    pub mime: &'static str,
    /// `verifyWebp` — true hanya WEBP (RIFF....WEBP).
    pub verify_webp: bool,
}

/// `MAX_IMAGE_BYTES` asal — `10 * 1024 * 1024` (10MB).
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// `FETCH_TIMEOUT_MS` asal — `10000`.
pub const FETCH_TIMEOUT_MS: u64 = 10000;

/// `IMAGE_SIGNATURES` asal — urutan dan nilai persis asal.
pub const IMAGE_SIGNATURES: &[ImageSignature] = &[
    ImageSignature { sig: &[0x89, 0x50, 0x4e, 0x47], offset: 0, mime: "image/png", verify_webp: false },
    ImageSignature { sig: &[0xff, 0xd8, 0xff], offset: 0, mime: "image/jpeg", verify_webp: false },
    ImageSignature { sig: &[0x47, 0x49, 0x46, 0x38], offset: 0, mime: "image/gif", verify_webp: false },
    ImageSignature { sig: &[0x52, 0x49, 0x46, 0x46], offset: 0, mime: "image/webp", verify_webp: true },
    ImageSignature { sig: &[0x42, 0x4d], offset: 0, mime: "image/bmp", verify_webp: false },
];

/// `BLOCKED_HOSTS` asal — host/IP yang tidak boleh di-fetch (SSRF guard).
pub const BLOCKED_HOSTS: &[&str] = &[
    "localhost",
    "127.0.0.1",
    "0.0.0.0",
    "::1",
    "169.254.169.254",
    "metadata.google.internal",
];

pub fn module_name() -> &'static str {
    "open-sse/config/mediaConfig.js"
}
