//! Port dari 9router `src/lib/oauth/services/cursor.js` — CursorService (import token IDE).
//! Mapping: generateChecksum→generate_checksum, buildHeaders→build_headers,
//! detectOS→detect_os, detectArch→detect_arch, validateImportToken→validate_import_token,
//! extractUserInfo→extract_user_info, getTokenStorageInstructions→token_storage_instructions.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::collections::HashMap;

use crate::oauth::services::http::base64_std;
use crate::oauth::providerHelpers::decode_jwt_payload;
use crate::oauth::constants::oauth::{cursor_config, cursor_token_storage_paths};

#[derive(Debug, Clone)]
pub struct CursorService;

#[derive(Debug, Clone)]
pub struct CursorImportResult {
    pub access_token: String,
    pub machine_id: String,
    pub expires_in: i64,
    pub auth_method: String,
}

#[derive(Debug, Clone)]
pub struct CursorUserInfo {
    pub email: Option<String>,
    pub user_id: Option<String>,
}

impl CursorService {
    pub fn new() -> Self { CursorService }

    /// generateChecksum(machineId) — XOR time-string dengan rolling key awal 165, base64.
    pub fn generate_checksum(&self, machine_id: &str) -> String {
        let timestamp = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
            .to_string();
        let mut key: u32 = 165;
        let mut encoded: Vec<u8> = Vec::with_capacity(timestamp.len());
        for &b in timestamp.as_bytes() {
            encoded.push(b ^ (key as u8));
            key = (key + b as u32) & 0xff;
        }
        format!("{},{}", base64_std(&encoded), machine_id)
    }

    /// buildHeaders(accessToken, machineId, ghostMode=false)
    pub fn build_headers(&self, access_token: &str, machine_id: &str, ghost_mode: bool) -> HashMap<String, String> {
        let c = cursor_config();
        let checksum = self.generate_checksum(machine_id);
        HashMap::from([
            ("Authorization".into(), format!("Bearer {}", access_token)),
            ("Content-Type".into(), "application/connect+proto".into()),
            ("Connect-Protocol-Version".into(), "1".into()),
            ("x-cursor-client-version".into(), c.clientVersion.clone()),
            ("x-cursor-client-type".into(), c.clientType2.clone()),
            ("x-cursor-client-os".into(), self.detect_os()),
            ("x-cursor-client-arch".into(), self.detect_arch()),
            ("x-cursor-client-device-type".into(), "desktop".into()),
            ("x-cursor-checksum".into(), checksum),
            ("x-ghost-mode".into(), if ghost_mode { "true" } else { "false" }.into()),
        ])
    }

    /// detectOS()
    pub fn detect_os(&self) -> String {
        match std::env::consts::OS {
            "windows" => "windows".into(),
            "macos" => "macos".into(),
            _ => "linux".into(),
        }
    }

    /// detectArch()
    pub fn detect_arch(&self) -> String {
        match std::env::consts::ARCH {
            "x86_64" => "x86_64".into(),
            "aarch64" => "aarch64".into(),
            a => a.to_string(),
        }
    }

    /// validateImportToken(accessToken, machineId) — validasi format saja (protobuf di executor).
    pub async fn validate_import_token(&self, access_token: &str, machine_id: &str) -> Result<CursorImportResult> {
        if access_token.trim().is_empty() {
            anyhow::bail!("Access token is required");
        }
        if machine_id.trim().is_empty() {
            anyhow::bail!("Machine ID is required");
        }
        if access_token.starts_with("cursor-safe-storage:") {
            anyhow::bail!("This Cursor login is encrypted at rest. Auto-import decrypts the Cursor Safe Storage keychain item; pasting the database value will not work.");
        }
        if access_token.len() < 50 {
            anyhow::bail!("Invalid token format. Token appears too short.");
        }
        // /^[a-f0-9-]{32,}$/i pada machineId tanpa '-' (asal: replace(/-/g,"") lalu test).
        let stripped: String = machine_id.chars().filter(|c| *c != '-').collect();
        let valid = stripped.len() >= 32
            && stripped.bytes().all(|b| b.is_ascii_hexdigit());
        if !valid {
            anyhow::bail!("Invalid machine ID format. Expected UUID format.");
        }
        Ok(CursorImportResult {
            access_token: access_token.to_string(),
            machine_id: machine_id.to_string(),
            expires_in: 86400,
            auth_method: "imported".into(),
        })
    }

    /// extractUserInfo(accessToken) — JWT payload email/sub bila token JWT.
    pub fn extract_user_info(&self, access_token: &str) -> Option<CursorUserInfo> {
        let payload = decode_jwt_payload(access_token)?;
        Some(CursorUserInfo {
            email: payload.get("email").and_then(|v| v.as_str())
                .or_else(|| payload.get("sub").and_then(|v| v.as_str())).map(|s| s.to_string()),
            user_id: payload.get("sub").and_then(|v| v.as_str())
                .or_else(|| payload.get("user_id").and_then(|v| v.as_str())).map(|s| s.to_string()),
        })
    }

    /// getTokenStorageInstructions() — teks petunjuk asal (title/steps/alternativeMethod).
    pub fn token_storage_instructions(&self) -> (String, Vec<String>, Vec<String>) {
        let paths = cursor_token_storage_paths();
        let get = |k: &str| paths.get(k).cloned().unwrap_or_default();
        (
            "How to get your Cursor token".into(),
            vec![
                "1. Open Cursor IDE and make sure you're logged in".into(),
                "2. Find the state.vscdb file:".into(),
                format!("   - Linux: {}", get("linux")),
                format!("   - macOS: {}", get("macos")),
                format!("   - Windows: {}", get("windows")),
                "3. Open the database with SQLite browser or CLI:".into(),
                "   sqlite3 state.vscdb \"SELECT value FROM itemTable WHERE key='cursorAuth/accessToken'\"".into(),
                "4. Also get the machine ID:".into(),
                "   sqlite3 state.vscdb \"SELECT value FROM itemTable WHERE key='storage.serviceMachineId'\"".into(),
                "5. Paste both values in the form below".into(),
            ],
            vec![
                "Or use this one-liner to get both values:".into(),
                "sqlite3 state.vscdb \"SELECT key, value FROM itemTable WHERE key IN ('cursorAuth/accessToken', 'storage.serviceMachineId')\"".into(),
            ],
        )
    }
}

impl Default for CursorService { fn default() -> Self { Self::new() } }
