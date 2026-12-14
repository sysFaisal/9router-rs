//! Port dari 9router `src/mitm/cert/generate.js`.
//!
//! ponytail: `get_cert_for_domain` gagal (None) bila leaf generation
//! seam di `rootCA.rs` belum tersedia — perilaku asal pada error
//! (`console.error` + return null), bukan sukses palsu.

/// Generate Root CA (one-time setup). Delegasi ke `rootCA::generate_root_ca`.
pub fn generate_cert() -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    crate::stub_mitm_cert_rootCA::generate_root_ca()
}

/// Cert untuk domain spesifik (dipakai SNI callback di server.js).
/// Mengembalikan None bila Root CA hilang / leaf belum bisa dibuat.
pub fn get_cert_for_domain(domain: &str) -> Option<(String, String)> {
    let root_ca = match crate::stub_mitm_cert_rootCA::load_root_ca() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Failed to generate cert for {domain}: {e}");
            return None;
        }
    };
    match crate::stub_mitm_cert_rootCA::generate_leaf_cert(domain, &root_ca) {
        Ok((key, cert)) => Some((key, cert)),
        Err(e) => {
            eprintln!("Failed to generate cert for {domain}: {e}");
            None
        }
    }
}
