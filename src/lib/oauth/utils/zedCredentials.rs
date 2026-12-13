//! Port dari 9router `src/lib/oauth/utils/zedCredentials.js`.
//! Baca kredensial sesi Zed dari OS secret store + system_id dari kv_store SQLite.
//! JS better-sqlite3 → tidak ada di Rust; fallback CLI `sqlite3` (cabang kedua JS) yang dipakai.
//! ponytail: cabang better-sqlite3 tidak diport — sqlite3 CLI selalu dicoba; tambah driver
//! sqlx read-only bila lingkungan target tidak punya binary sqlite3.

use std::path::PathBuf;
use std::process::Stdio;

pub const ZED_DEFAULT_CREDENTIALS_URL: &str = "https://zed.dev";
pub const ZED_KEYRING_LABEL: &str = "zed-github-account";

fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn get_zed_settings_paths() -> Vec<PathBuf> {
    let home = home_dir();
    match std::env::consts::OS {
        "macos" => vec![home.join("Library/Application Support/Zed/settings.json")],
        "windows" => {
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData").join("Local"));
            vec![local.join("Zed").join("settings.json")]
        }
        _ => {
            let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            vec![xdg.join("zed").join("settings.json")]
        }
    }
}

/// getZedGlobalDbPaths() — kandidat kv_store Zed (system_id).
pub fn get_zed_global_db_paths() -> Vec<PathBuf> {
    let home = home_dir();
    let channels = ["0-global", "0-stable", "0-preview"];
    let base = match std::env::consts::OS {
        "macos" => home.join("Library/Application Support/Zed/db"),
        "windows" => std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local")).join("Zed").join("db"),
        _ => std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share")).join("zed").join("db"),
    };
    channels.iter().map(|c| base.join(c).join("db.sqlite")).collect()
}

/// resolveZedCredentialsUrl() — settings.json credentials_url → server_url → default.
pub async fn resolve_zed_credentials_url() -> String {
    for p in get_zed_settings_paths() {
        if let Ok(raw) = tokio::fs::read_to_string(&p).await {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                let url = v.get("credentials_url").and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| v.get("server_url").and_then(|x| x.as_str()).filter(|s| !s.is_empty()));
                if let Some(u) = url {
                    return u.trim_end_matches('/').to_string();
                }
            }
        }
    }
    ZED_DEFAULT_CREDENTIALS_URL.to_string()
}

async fn query_kv_store(db_path: &PathBuf, key: &str) -> Option<String> {
    let sql = format!("SELECT value FROM kv_store WHERE key='{}' LIMIT 1;",
        key.replace('\'', "''"));
    let out = tokio::process::Command::new("sqlite3")
        .arg(db_path).arg(sql)
        .stdout(Stdio::piped()).stderr(Stdio::null())
        .output().await.ok()?;
    if !out.status.success() { return None; }
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}

/// readZedSystemId() — system_id dari kv_store pertama yang ada.
pub async fn read_zed_system_id() -> Option<String> {
    for p in get_zed_global_db_paths() {
        if !p.exists() { continue; }
        if let Some(v) = query_kv_store(&p, "system_id").await {
            let t = v.trim().to_string();
            if !t.is_empty() { return Some(t); }
        }
    }
    None
}

/// readZedIdeCredentials() hasil: {found, userId?, accessToken?, systemId?, credentialsUrl?, error?}
#[derive(Debug, Clone)]
pub struct ZedIdeCredentials {
    pub found: bool,
    pub user_id: Option<String>,
    pub access_token: Option<String>,
    pub system_id: Option<String>,
    pub credentials_url: String,
    pub error: Option<String>,
}

struct CredPair { user_id: String, access_token: String }

async fn run_capture(cmd: &str, args: &[&str], timeout_ms: u64) -> Result<(String, String), String> {
    let fut = tokio::process::Command::new(cmd)
        .args(args).stdout(Stdio::piped()).stderr(Stdio::piped())
        .output();
    match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), fut).await {
        Ok(Ok(o)) => Ok((String::from_utf8_lossy(&o.stdout).into_owned(),
                          String::from_utf8_lossy(&o.stderr).into_owned())),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timeout".to_string()),
    }
}

/// parseSecretToolSearch(stdout) — JS regex ke satu objek {label, username, secret}.
pub fn parse_secret_tool_search(stdout: &str) -> Vec<SecretToolItem> {
    let grab = |pat: &str| -> Option<String> {
        for line in stdout.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == pat { return Some(v.trim().to_string()); }
            }
        }
        None
    };
    let username = grab("attribute.username");
    let label = grab("label");
    let secret = grab("secret");
    if username.is_none() && secret.is_none() && label.is_none() { return vec![]; }
    vec![SecretToolItem { label, username, secret }]
}

#[derive(Debug, Clone)]
pub struct SecretToolItem {
    pub label: Option<String>,
    pub username: Option<String>,
    pub secret: Option<String>,
}

async fn read_linux_credentials(credentials_url: &str) -> Result<CredPair, String> {
    match run_capture("secret-tool", &["search", "--all", "url", credentials_url], 8000).await {
        Ok((stdout, stderr)) => {
            let items = parse_secret_tool_search(&format!("{stderr}\n{stdout}"));
            let m = items.iter().find(|i| i.label.as_deref() == Some(ZED_KEYRING_LABEL))
                .or_else(|| items.first());
            if let Some(m) = m {
                if let (Some(u), Some(s)) = (&m.username, &m.secret) {
                    if !u.is_empty() && !s.is_empty() {
                        return Ok(CredPair { user_id: u.clone(), access_token: s.clone() });
                    }
                }
            }
        }
        Err(e) => {
            if e.contains("No such file") || e.contains("os error 2") {
                return Err("secret-tool not found (install libsecret / secret-tools)".into());
            }
            // Versi lama: exit non-zero tapi output berguna ada di error.
            let items = parse_secret_tool_search(&e);
            if let Some(m) = items.first() {
                if let (Some(u), Some(s)) = (&m.username, &m.secret) {
                    return Ok(CredPair { user_id: u.clone(), access_token: s.clone() });
                }
            }
        }
    }
    // Fallback lookup (JS cabang kedua).
    let (stdout, _) = run_capture("secret-tool", &["lookup", "url", credentials_url], 8000).await
        .map_err(|e| if e.contains("No such file") || e.contains("os error 2") {
            "secret-tool not found (install libsecret / secret-tools)".to_string()
        } else { e })?;
    let access_token = stdout.trim().to_string();
    if access_token.is_empty() { return Err("Empty Zed keyring secret".into()); }
    let (stdout, stderr) = run_capture("secret-tool", &["search", "--all", "url", credentials_url], 8000).await
        .unwrap_or_default();
    let items = parse_secret_tool_search(&format!("{stderr}\n{stdout}"));
    let user_id = items.iter().find_map(|i| i.username.clone())
        .ok_or("Zed keyring entry missing username (user id)")?;
    Ok(CredPair { user_id, access_token })
}

/// parseSecurityPassword + unescape (macOS `security find-internet-password -g`).
pub fn parse_security_password(text: &str) -> Option<String> {
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("password:") {
            let rest = rest.trim();
            if rest.is_empty() { return Some(String::new()); }
            if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
                return Some(unescape_security_password(&rest[1..rest.len() - 1]));
            }
        }
    }
    None
}

fn unescape_security_password(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' { if let Some(n) = chars.next() { out.push(n); } } else { out.push(c); }
    }
    out
}

fn strip_url_scheme(url: &str) -> String {
    let u = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    u.trim_end_matches('/').to_string()
}

fn unique(v: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    for x in v { if !x.is_empty() && !seen.contains(&x) { seen.push(x); } }
    seen
}

async fn read_mac_credentials(credentials_url: &str) -> Result<CredPair, String> {
    let servers = unique(vec![
        credentials_url.to_string(),
        strip_url_scheme(credentials_url),
        "zed.dev".to_string(),
    ]);
    let mut last_err = String::new();
    for server in &servers {
        match run_capture("security", &["find-internet-password", "-s", server, "-g"], 8000).await {
            Ok((stdout, stderr)) => {
                let combined = format!("{stdout}\n{stderr}");
                let password = parse_security_password(&combined);
                let account = combined.lines().find_map(|l| {
                    // "acct"<blob>="..."
                    let l = l.trim();
                    l.strip_prefix("\"acct\"<blob>=")
                        .and_then(|r| r.trim().strip_prefix('"'))
                        .and_then(|r| r.strip_suffix('"'))
                        .map(|s| s.to_string())
                });
                let has_password = password.is_some();
                if let (Some(p), Some(a)) = (password, account) {
                    if !p.is_empty() && !a.is_empty() {
                        return Ok(CredPair { user_id: a, access_token: p });
                    }
                }
                if has_password {
                    last_err = "Found Zed keychain password but missing account (user id)".into();
                }
            }
            Err(e) => last_err = e,
        }
    }
    Err(if last_err.is_empty() { "Zed credentials not found in macOS Keychain".into() } else { last_err })
}

async fn read_windows_credentials(credentials_url: &str) -> Result<CredPair, String> {
    // Script PowerShell CredRead sama persis dengan asal (zedCredentials.js:readWindowsCredentials).
    let target = format!("zed:url={}", credentials_url);
    let script = format!(r#"
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class ZedCred {{
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct CREDENTIAL {{
    public uint Flags; public uint Type; public string TargetName; public string Comment;
    public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
    public uint CredentialBlobSize; public IntPtr CredentialBlob; public uint Persist;
    public uint AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName;
  }}
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  public static extern bool CredRead(string target, uint type, uint reservedFlag, out IntPtr credentialPtr);
  [DllImport("advapi32.dll", SetLastError = true)]
  public static extern void CredFree(IntPtr buffer);
  public static string Read(string target) {{
    IntPtr p;
    if (!CredRead(target, 1, 0, out p)) return null;
    try {{
      var c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL));
      string secret = "";
      if (c.CredentialBlob != IntPtr.Zero && c.CredentialBlobSize > 0) {{
        byte[] bytes = new byte[c.CredentialBlobSize];
        Marshal.Copy(c.CredentialBlob, bytes, 0, (int)c.CredentialBlobSize);
        secret = Encoding.UTF8.GetString(bytes);
      }}
      return (c.UserName ?? "") + "\n" + secret;
    }} finally {{ CredFree(p); }}
  }}
}}
"@
$r = [ZedCred]::Read({target_json})
if ($null -eq $r) {{ exit 2 }}
Write-Output $r
"#, target_json = serde_json::json!(target).to_string());
    let (stdout, stderr) = run_capture("powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &script], 15000).await
        .map_err(|e| e)?;
    let text: String = stdout.trim_start_matches('\u{feff}').to_string();
    // Cmdline nonaktif di Linux: cabang ini tidak terjangkau di platform non-win32.
    let _ = &stderr;
    let Some(nl) = text.find('\n') else {
        return Err("Malformed Windows credential payload".into());
    };
    let user_id = text[..nl].trim().to_string();
    let access_token = text[nl + 1..].trim_end_matches(['\r', '\n']).to_string();
    if user_id.is_empty() || access_token.is_empty() {
        return Err("Windows Credential Manager entry missing username or secret".into());
    }
    Ok(CredPair { user_id, access_token })
}

/// readZedIdeCredentials()
pub async fn read_zed_ide_credentials() -> ZedIdeCredentials {
    let credentials_url = resolve_zed_credentials_url().await;
    let pair: Result<CredPair, String> = match std::env::consts::OS {
        "linux" => read_linux_credentials(&credentials_url).await,
        "macos" => read_mac_credentials(&credentials_url).await,
        "windows" => read_windows_credentials(&credentials_url).await,
        other => Err(format!("Zed auto-import is not supported on platform {}", other)),
    };
    match pair {
        Ok(p) if !p.user_id.is_empty() && !p.access_token.is_empty() => {
            let system_id = read_zed_system_id().await
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            ZedIdeCredentials {
                found: true, user_id: Some(p.user_id), access_token: Some(p.access_token),
                system_id: Some(system_id), credentials_url, error: None,
            }
        }
        Ok(_) => ZedIdeCredentials {
            found: false, user_id: None, access_token: None, system_id: None, credentials_url,
            error: Some("Zed IDE session not found in the system keyring. Sign in to Zed, then retry.".into()),
        },
        Err(e) => ZedIdeCredentials {
            found: false, user_id: None, access_token: None, system_id: None, credentials_url,
            error: Some(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_secret_tool() {
        let s = "attribute.url = https://zed.dev\nattribute.username = 12345\nlabel = zed-github-account\nsecret = tok\n";
        let items = parse_secret_tool_search(s);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].username.as_deref(), Some("12345"));
        assert_eq!(items[0].secret.as_deref(), Some("tok"));
    }

    #[test]
    fn parse_security_pw() {
        assert_eq!(parse_security_password("password: \"a\\\"b\"").as_deref(), Some("a\"b"));
        assert_eq!(parse_security_password("password: ").as_deref(), Some(""));
        assert_eq!(parse_security_password("nope"), None);
    }
}
