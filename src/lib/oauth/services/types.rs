//! Tipe lokal Agent F (scope: tidak menulis DB).
//! `getServerCredentials()` di JS asal membaca `src/lib/oauth/config/index.js` yang
//! TIDAK ADA di repo asal (import putus di semua service CLI) — di sini didefinisikan
//! sebagai struct lokal. Koordinator menyambung ke config nyata nanti; fungsi save_tokens
//! di tiap service menerima struct ini sebagai argumen (bukan global).

/// getServerCredentials() JS: { server, token, userId }
#[derive(Debug, Clone)]
pub struct ServerCredentials {
    pub server: String,
    pub token: String,
    pub user_id: String,
}

impl ServerCredentials {
    /// ponytail: config/index.js asal hilang di repo; default env-based.
    /// Ganti dengan pembaca config nyata saat koordinator menyambung.
    pub fn from_env() -> Self {
        ServerCredentials {
            server: std::env::var("OAUTH_CLI_SERVER").unwrap_or_default(),
            token: std::env::var("OAUTH_CLI_TOKEN").unwrap_or_default(),
            user_id: std::env::var("OAUTH_CLI_USER_ID").unwrap_or_default(),
        }
    }
}

/// POST JSON ke server CLI asal (`${server}/api/cli/providers/<id>`) — pola saveTokens
/// semua service CLI. Mengembalikan body JSON respons.
pub async fn post_save_tokens(
    creds: &ServerCredentials,
    provider_path: &str,
    body: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let resp = reqwest::Client::new()
        .post(format!("{}/api/cli/providers/{}", creds.server, provider_path))
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", creds.token))
        .header("X-User-Id", &creds.user_id)
        .json(&body)
        .send().await?;
    if !resp.status().is_success() {
        let err: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
        anyhow::bail!("{}", err.get("error").and_then(|v| v.as_str()).unwrap_or("Failed to save tokens"));
    }
    Ok(resp.json().await?)
}
