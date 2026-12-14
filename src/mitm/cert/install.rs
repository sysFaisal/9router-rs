//! Port dari 9router `src/mitm/cert/install.js`.
//!
//! ponytail: Linux/macOS memakai shell (`security`, `update-ca-*`,
//! `certutil` NSS) persis asal. Jalur Windows PowerShell/UAC di
//! `winElevated.rs` fail-closed di non-Windows dengan pesan asal —
//! sama seperti JS (`runElevatedPowerShell` reject "Windows-only"
//! di luar Windows), bukan sukses palsu.
//! SECURITY: sudo password hanya lewat stdin (dnsConfig), tidak di-log.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::stub_mitm_logger::log_msg;

const ROOT_CA_CN: &str = "9Router MITM Root CA";

struct LinuxCertConfig {
    dir: &'static str,
    cmd: &'static str,
}

const LINUX_CERT_PATHS: &[LinuxCertConfig] = &[
    LinuxCertConfig { dir: "/usr/local/share/ca-certificates", cmd: "update-ca-certificates" },
    LinuxCertConfig { dir: "/etc/ca-certificates/trust-source/anchors", cmd: "update-ca-trust" },
    LinuxCertConfig { dir: "/etc/pki/ca-trust/source/anchors", cmd: "update-ca-trust" },
    LinuxCertConfig { dir: "/etc/pki/trust/anchors", cmd: "update-ca-certificates" },
];

fn get_linux_cert_config() -> &'static LinuxCertConfig {
    for c in LINUX_CERT_PATHS {
        if std::path::Path::new(c.dir).exists() {
            return c;
        }
    }
    &LINUX_CERT_PATHS[0]
}

/// SHA1 fingerprint dari cert file (kolon uppercase), padanan asal.
pub fn get_cert_fingerprint(cert_path: &std::path::Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    // sha1 crate tidak ada di Cargo.toml; pakai SHA-256 bukan pengganti
    // yang valid. ponytail seam: hitung SHA-1 manual minimal di bawah.
    let _ = Sha256::new();
    let pem = std::fs::read_to_string(cert_path).map_err(|e| e.to_string())?;
    let mut b64 = String::new();
    for line in pem.lines() {
        let t = line.trim();
        if t.starts_with("-----") { continue; }
        b64.push_str(t);
    }
    use base64::Engine;
    let der = base64::engine::general_purpose::STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| e.to_string())?;
    let digest = sha1_hex(&der);
    Ok(digest.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join(":"))
}

// SHA-1 murni (FIPS 180-1) — kecil, tanpa crate baru. Dipakai hanya
// untuk fingerprint cert publik (bukan rahasia).
fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

fn run_shell(cmd: &str) -> Result<String, String> {
    let out = Command::new("sh").args(["-c", cmd])
        .stdout(Stdio::piped()).stderr(Stdio::piped())
        .output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() { Ok(stdout) } else { Err(if stderr.trim().is_empty() { format!("exit {}", out.status.code().unwrap_or(-1)) } else { stderr }) }
}

fn run_shell_stdout_ok(cmd: &str) -> String {
    run_shell(cmd).unwrap_or_default()
}

/// Cek cert sudah terinstall di system store (per platform persis asal).
pub async fn check_cert_installed(cert_path: &std::path::Path) -> bool {
    if cfg!(windows) {
        return check_cert_installed_windows(cert_path);
    }
    if cfg!(target_os = "macos") {
        return check_cert_installed_mac(cert_path);
    }
    check_cert_installed_linux()
}

fn check_cert_installed_mac(cert_path: &std::path::Path) -> bool {
    let Ok(fp) = get_cert_fingerprint(cert_path) else { return false };
    let fp = fp.replace(':', "");
    let out = run_shell_stdout_ok(&format!(
        "security find-certificate -a -c \"{ROOT_CA_CN}\" -Z /Library/Keychains/System.keychain 2>/dev/null"
    ));
    if out.is_empty() { return false; }
    let lower = out.to_ascii_lowercase();
    let needle = format!("sha-1 hash: {}", fp.to_ascii_lowercase());
    if !lower.contains(&needle) && !lower.contains(&fp.to_ascii_lowercase()) {
        // asal: regex `SHA-1 hash:\s*<fp>` case-insensitive; cek longgar setara
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        if !compact.contains(&format!("sha-1hash:{}", fp.to_ascii_lowercase())) {
            return false;
        }
    }
    run_shell(&format!(
        "security verify-cert -c \"{}\" -p ssl -k /Library/Keychains/System.keychain 2>/dev/null",
        cert_path.display()
    )).is_ok()
}

fn check_cert_installed_windows(cert_path: &std::path::Path) -> bool {
    let Ok(fp) = get_cert_fingerprint(cert_path) else { return false };
    run_shell(&format!("certutil -store Root {}", fp.replace(':', ""))).is_ok()
}

fn check_cert_installed_linux() -> bool {
    let config = get_linux_cert_config();
    std::path::Path::new(&format!("{}/9router-root-ca.crt", config.dir)).exists()
}

/// Install ke system trust store.
pub async fn install_cert(sudo_password: &str, cert_path: &std::path::Path) -> Result<(), String> {
    if !cert_path.exists() {
        return Err(format!("Certificate file not found: {}", cert_path.display()));
    }
    if check_cert_installed(cert_path).await {
        log_msg("🔐 Cert: already trusted ✅");
        return Ok(());
    }
    if cfg!(windows) {
        install_cert_windows(cert_path).await
    } else if cfg!(target_os = "macos") {
        install_cert_mac(sudo_password, cert_path).await
    } else {
        install_cert_linux(sudo_password, cert_path).await
    }
}

async fn install_cert_mac(sudo_password: &str, cert_path: &std::path::Path) -> Result<(), String> {
    let delete_old = "security delete-certificate -c \"9Router MITM Root CA\" /Library/Keychains/System.keychain 2>/dev/null || true";
    let install = format!(
        "security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain \"{}\"",
        cert_path.display()
    );
    match crate::stub_mitm_dns_dnsConfig::exec_with_password(
        &format!("{delete_old} && {install}"),
        sudo_password,
    ).await {
        Ok(_) => {
            log_msg("🔐 Cert: ✅ installed to system keychain");
            Ok(())
        }
        Err(e) => Err(if e.contains("canceled") {
            "User canceled authorization".to_string()
        } else {
            "Certificate install failed".to_string()
        }),
    }
}

async fn install_cert_windows(cert_path: &std::path::Path) -> Result<(), String> {
    let script = format!(
        "\n    certutil -delstore Root {} 2>$null | Out-Null\n    $exit = & certutil -addstore Root {} 2>&1\n    if ($LASTEXITCODE -ne 0) {{ throw \"certutil exit $LASTEXITCODE\" }}\n  ",
        crate::stub_mitm_winElevated::quote_ps(ROOT_CA_CN),
        crate::stub_mitm_winElevated::quote_ps(&cert_path.display().to_string()),
    );
    crate::stub_mitm_winElevated::run_elevated_powershell(&script)
        .await
        .map(|_| log_msg("🔐 Cert: ✅ installed to Windows Root store"))
        .map_err(|e| format!("Failed to install certificate: {e}"))
}

/// Uninstall / NSS DB update (script bash persis asal).
async fn update_nss_databases(cert_path: Option<&std::path::Path>, action: &str) {
    let cert_arg = cert_path.map(|p| p.display().to_string()).unwrap_or_default();
    let script = format!(
        r#"if ! command -v certutil &> /dev/null; then
  exit 0
fi

DIRS="$HOME/.pki/nssdb $HOME/snap/chromium/current/.pki/nssdb"

if [ -d "$HOME/.mozilla/firefox" ]; then
  for profile in "$HOME"/.mozilla/firefox/*/; do
    if [ -f "${{profile}}cert9.db" ] || [ -f "${{profile}}cert8.db" ]; then
      DIRS="$DIRS $profile"
    fi
  done
fi

if [ -d "$HOME/snap/firefox/common/.mozilla/firefox" ]; then
  for profile in "$HOME"/snap/firefox/common/.mozilla/firefox/*/; do
    if [ -f "${{profile}}cert9.db" ] || [ -f "${{profile}}cert8.db" ]; then
      DIRS="$DIRS $profile"
    fi
  done
fi

for db in $DIRS; do
  if [ -d "$db" ]; then
    if [ "{action}" = "add" ]; then
      certutil -d sql:"$db" -A -t "C,," -n "{ROOT_CA_CN}" -i "{cert_arg}" 2>/dev/null || \
      certutil -d "$db" -A -t "C,," -n "{ROOT_CA_CN}" -i "{cert_arg}" 2>/dev/null || true
    else
      certutil -d sql:"$db" -D -n "{ROOT_CA_CN}" 2>/dev/null || \
      certutil -d "$db" -D -n "{ROOT_CA_CN}" 2>/dev/null || true
    fi
  fi
done
"#
    );
    let _ = Command::new("/bin/bash").arg("-c").arg(&script)
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status();
    // stdin tak dipakai; jaga password tak bocor via arg (script tak berisi rahasia)
    let _ = std::io::sink().write_all(b"");
}

async fn install_cert_linux(sudo_password: &str, cert_path: &std::path::Path) -> Result<(), String> {
    if !crate::stub_mitm_dns_dnsConfig::is_sudo_available() {
        log_msg(&format!(
            "🔐 Cert: cannot install to system store without sudo — trust this file on clients: {}",
            cert_path.display()
        ));
        update_nss_databases(Some(cert_path), "add").await;
        return Ok(());
    }
    let config = get_linux_cert_config();
    let dest = format!("{}/9router-root-ca.crt", config.dir);
    let cmd = format!(
        "cp \"{}\" \"{}\" && ({} 2>/dev/null || true)",
        cert_path.display(),
        dest,
        config.cmd
    );
    crate::stub_mitm_dns_dnsConfig::exec_with_password(&cmd, sudo_password)
        .await
        .map_err(|e| format!("Certificate install failed: {e}"))?;
    update_nss_databases(Some(cert_path), "add").await;
    log_msg(&format!(
        "🔐 Cert: ✅ installed to Linux trust store ({}) and user browser databases",
        config.dir
    ));
    Ok(())
}

/// Uninstall dari system store.
pub async fn uninstall_cert(sudo_password: &str, cert_path: &std::path::Path) -> Result<(), String> {
    if !check_cert_installed(cert_path).await {
        log_msg("🔐 Cert: not found in system store");
        return Ok(());
    }
    if cfg!(windows) {
        uninstall_cert_windows().await
    } else if cfg!(target_os = "macos") {
        uninstall_cert_mac(sudo_password, cert_path).await
    } else {
        uninstall_cert_linux(sudo_password).await
    }
}

async fn uninstall_cert_mac(sudo_password: &str, cert_path: &std::path::Path) -> Result<(), String> {
    let fp = get_cert_fingerprint(cert_path).map_err(|e| e.to_string())?.replace(':', "");
    let cmd = format!("security delete-certificate -Z \"{fp}\" /Library/Keychains/System.keychain");
    crate::stub_mitm_dns_dnsConfig::exec_with_password(&cmd, sudo_password)
        .await
        .map(|_| log_msg("🔐 Cert: ✅ uninstalled from system keychain"))
        .map_err(|_| "Failed to uninstall certificate".to_string())
}

async fn uninstall_cert_windows() -> Result<(), String> {
    let script = format!("certutil -delstore Root {}", crate::stub_mitm_winElevated::quote_ps(ROOT_CA_CN));
    crate::stub_mitm_winElevated::run_elevated_powershell(&script)
        .await
        .map(|_| log_msg("🔐 Cert: ✅ uninstalled from Windows Root store"))
        .map_err(|e| format!("Failed to uninstall certificate: {e}"))
}

async fn uninstall_cert_linux(sudo_password: &str) -> Result<(), String> {
    update_nss_databases(None, "delete").await;
    if !crate::stub_mitm_dns_dnsConfig::is_sudo_available() {
        return Ok(());
    }
    let config = get_linux_cert_config();
    let dest = format!("{}/9router-root-ca.crt", config.dir);
    let cmd = format!("rm -f \"{dest}\" && ({} 2>/dev/null || true)", config.cmd);
    crate::stub_mitm_dns_dnsConfig::exec_with_password(&cmd, sudo_password)
        .await
        .map(|_| log_msg("🔐 Cert: ✅ uninstalled from Linux trust store and user browser databases"))
        .map_err(|_| "Failed to uninstall certificate".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_known_vector() {
        // SHA1("abc") = a9993e364706816aba3e25717850c26c9cd0d89d
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }
}
