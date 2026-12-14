//! ponytail: port dari 9router `open-sse/services/minimaxCodeUsage.js`
//!
//! MiniMax Code account usage — credits balance, plan tier, and M Plan rate
//! windows, read the way MiniMax Code itself reads them (its signed account
//! API).
//!
//! Security: `SIGN_SECRET` adalah kredensial signing upstream persis asal
//! (protokol mcode); jangan log atau teruskan ke klien. Header
//! `Authorization: Bearer <access>` tidak pernah masuk pesan error/log.

use crate::open_sse_services_minimax_code_lease::{
    get_lease_token, is_lease_connection,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

const SIGN_SECRET: &str = "I*7Cf%WZ#S&%1RlZJ&C2";

/// `SITES` asal.
#[derive(Debug, Clone)]
pub struct MinimaxSite {
    pub agent: &'static str,
    pub platform: &'static str,
    pub lang: &'static str,
}

pub fn minimax_site(provider: &str) -> Option<MinimaxSite> {
    match provider {
        // CN quirk: chat host is agent.minimax.cn but the account API lives
        // on agent.minimaxi.com (plugin SITES table).
        "minimax-code" => Some(MinimaxSite {
            agent: "https://agent.minimaxi.com",
            platform: "https://www.minimaxi.com",
            lang: "zh",
        }),
        "minimax-code-global" => Some(MinimaxSite {
            agent: "https://agent.minimax.io",
            platform: "https://platform.minimax.io",
            lang: "en",
        }),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// MD5 (RFC 1321) — padanan `createHash("md5")` asal (Cargo.toml tidak punya
// crate md5 dan tidak boleh diubah). Pola sama dengan qoder/cosy.rs.
// ---------------------------------------------------------------------------

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, //
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, //
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, //
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5(data: &[u8]) -> [u8; 16] {
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_le_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let k = MD5_K[i];
            let tmp = f
                .wrapping_add(a)
                .wrapping_add(k)
                .wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(tmp.rotate_left(MD5_S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

fn md5_hex(input: &str) -> String {
    md5(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn obj(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| v.is_object())
}

fn num(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite())
}

fn str_field<'a>(object: Option<&'a Value>, key: &str) -> Option<&'a str> {
    object
        .and_then(|o| o.get(key))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim())
}

/// Hasil `signedAccountRequest` asal.
#[derive(Debug, Clone)]
pub struct SignedAccountRequest {
    pub url: String,
    pub method: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

fn encode_uri_component(value: &str) -> String {
    // encodeURIComponent asal: A-Za-z0-9 - _ . ! ~ * ' ( ) tidak di-escape.
    let mut out = String::new();
    for byte in value.bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn form_encode(value: &str) -> String {
    // URLSearchParams serialization (application/x-www-form-urlencoded).
    let mut out = String::new();
    for byte in value.bytes() {
        let pass = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'*');
        match byte {
            b' ' => out.push('+'),
            _ if pass => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Build a signed request of MiniMax Code's account API, as mcode signs one.
pub fn signed_account_request(
    site: &MinimaxSite,
    path: &str,
    access: &str,
    user_id: Option<&str>,
    body: Option<&Value>,
    now_ms: u64,
    tz_offset_sec: i64,
) -> SignedAccountRequest {
    let base = site.agent.trim_end_matches('/');
    let full_url = format!("{base}{path}");
    let (origin_path, _) = split_url_path_query(&full_url);
    let user = user_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("0");
    let params: &[(&str, String)] = &[
        ("device_platform", "mcode".to_string()),
        ("biz_id", "3".to_string()),
        ("app_id", "3001".to_string()),
        ("version_code", "22201".to_string()),
        ("unix", now_ms.to_string()),
        ("timezone_offset", tz_offset_sec.to_string()),
        ("sys_language", site.lang.to_string()),
        ("lang", site.lang.to_string()),
        ("device_id", "0".to_string()),
        ("os_name", std::env::consts::OS.to_string()),
        ("browser_name", "mcode".to_string()),
        ("user_id", user.to_string()),
        ("client", "mcode".to_string()),
    ];
    let query = params
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let url = format!("{full_url}?{query}");
    let at = format!("{origin_path}?{query}");
    let ts = now_ms / 1000;
    let json_body = body.map(|b| serde_json::to_string(b).unwrap_or_default());
    let now_md5 = md5_hex(&now_ms.to_string());
    let yy = match &json_body {
        None => md5_hex(&format!("{}_{}ooui", encode_uri_component(&at), now_md5)),
        Some(json) => md5_hex(&format!("{}_{json}{now_md5}ooui", encode_uri_component(&at))),
    };
    let x_signature = match &json_body {
        None => md5_hex(&format!("{ts}{SIGN_SECRET}")),
        Some(json) => md5_hex(&format!("{ts}{SIGN_SECRET}{json}")),
    };

    let mut headers = vec![
        ("Accept".to_string(), "application/json".to_string()),
        ("Content-Type".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), "MiniMaxCode".to_string()),
        ("Authorization".to_string(), format!("Bearer {access}")),
        ("yy".to_string(), yy),
        ("x-timestamp".to_string(), ts.to_string()),
        ("x-signature".to_string(), x_signature),
    ];
    if headers.is_empty() {
        headers.clear();
    }
    SignedAccountRequest {
        url,
        method: if json_body.is_some() { "POST" } else { "GET" },
        headers,
        body: json_body,
    }
}

fn split_url_path_query(url: &str) -> (String, String) {
    // "https://host/path?query" → ("/path", "query"); tanpa scheme → path apa adanya.
    let after_host = match url.splitn(3, '/').collect::<Vec<_>>().as_slice() {
        [scheme, _host, rest @ ..] if scheme.ends_with(':') => rest.join("/"),
        _ => url.trim_start_matches('/').to_string(),
    };
    match after_host.split_once('?') {
        Some((path, query)) => (format!("/{path}"), query.to_string()),
        None => (format!("/{after_host}"), String::new()),
    }
}

/// `class AccountRefused` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountRefused(pub String);

impl std::fmt::Display for AccountRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for AccountRefused {}

fn checked(env: &Value, what: &str) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    if let Some(si) = obj(env.get("statusInfo")) {
        if let Some(code) = num(si.get("code")) {
            if code != 0.0 {
                if code as i64 == 1000048 {
                    return Err(Box::new(AccountRefused(format!(
                        "{what}: the sign-in was refused"
                    ))));
                }
                let message = str_field(Some(si), "message")
                    .or_else(|| str_field(Some(si), "msg"))
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("status {}", code as i64));
                return Err(Box::<dyn std::error::Error + Send + Sync>::from(message));
            }
        }
    }
    if let Some(br) = obj(env.get("base_resp")) {
        if let Some(code) = num(br.get("status_code")) {
            if code != 0.0 {
                let message = str_field(Some(br), "status_msg")
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("status {}", code as i64));
                return Err(Box::<dyn std::error::Error + Send + Sync>::from(message));
            }
        }
    }
    Ok(env.clone())
}

type AccountFuture = Pin<Box<dyn Future<Output = Result<Value, Box<dyn std::error::Error + Send + Sync>>> + Send>>;

/// `accountCall` asal (fetch dengan timeout 15s).
pub async fn account_call(
    site: &MinimaxSite,
    path: &str,
    signed: &SignedAccountRequest,
    what: &str,
) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    let client = reqwest::Client::new();
    let mut req = match signed.method {
        "POST" => client.post(&signed.url),
        _ => client.get(&signed.url),
    }
    .timeout(Duration::from_secs(15));
    for (name, value) in &signed.headers {
        req = req.header(name.as_str(), value.as_str());
    }
    if let Some(body) = &signed.body {
        req = req.body(body.clone());
    }
    let res = req.send().await.map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
    })?;
    let status = res.status().as_u16();
    if status == 401 || status == 403 {
        return Err(Box::new(AccountRefused(format!(
            "{what}: the sign-in was refused (HTTP {status})"
        ))));
    }
    if !res.status().is_success() {
        return Err(Box::<dyn std::error::Error + Send + Sync>::from(format!(
            "{what}: HTTP {status}"
        )));
    }
    let text = res.text().await.unwrap_or_default();
    let env: Value = serde_json::from_str(&text)
        .ok()
        .filter(|v: &Value| (*v).is_object())
        .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
            Box::from(format!("{what}: not JSON"))
        })?;
    checked(&env, what)
}

fn local_tz_offset_sec() -> i64 {
    // -getTimezoneOffset()*60 asal; UTC difokuskan (test deterministik).
    0
}

/// Who the account is: realUserID, email, name (best-effort).
#[derive(Debug, Clone, PartialEq)]
pub struct MinimaxIdentity {
    pub real_user_id: String,
    pub email: Option<String>,
    pub name: Option<String>,
}

pub async fn get_minimax_code_identity(
    site: &MinimaxSite,
    access: &str,
) -> Result<MinimaxIdentity, Box<dyn std::error::Error + Send + Sync>> {
    let signed = signed_account_request(site, "/v1/api/user/info", access, None, None, now_ms(), local_tz_offset_sec());
    let env = account_call(site, "/v1/api/user/info", &signed, "account").await?;
    let data = obj(env.get("data"));
    let user = data
        .and_then(|d| obj(d.get("userInfo")).or_else(|| obj(d.get("user_info"))))
        .or_else(|| obj(env.get("userInfo")).or_else(|| obj(env.get("user_info"))));
    let id = user
        .and_then(|u| str_field(Some(u), "realUserID").or_else(|| str_field(Some(u), "real_user_id")))
        .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
            Box::from("account: no user id in the reply".to_string())
        })?
        .to_string();
    let first = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .filter_map(|k| user.and_then(|u| str_field(Some(u), k)))
            .map(str::to_string)
            .next()
    };
    Ok(MinimaxIdentity {
        real_user_id: id,
        email: first(&["userEmail", "email", "userMail", "user_email"]),
        name: first(&["name", "userName", "user_name"]),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Hasil `parseMembership` asal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Membership {
    pub has_token_plan: Option<bool>,
    pub op_group_id: Option<String>,
    pub tier: Option<String>,
    pub expires_at: Option<f64>,
    pub balance: Option<String>,
}

/// Read a membership answer (or workspace entry) as mcode does.
pub fn parse_membership(entry: Option<&Value>) -> Membership {
    let Some(entry) = entry else {
        return Membership::default();
    };
    let data = obj(entry.get("data"));
    let pick = |key: &str| -> Option<&Value> {
        entry.get(key).or_else(|| data.and_then(|d| d.get(key)))
    };
    let pick_str = |key: &str| -> Option<String> {
        pick(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
    };
    let has = pick("has_token_plan").and_then(|v| v.as_bool());
    let ends = num(pick("token_plan_expires_at"));
    let summary = obj(entry.get("op_credit_summary"))
        .or_else(|| data.and_then(|d| obj(d.get("op_credit_summary"))));
    let balance = summary
        .and_then(|s| str_field(Some(s), "total_remaining_amount"))
        .map(str::to_string)
        .or_else(|| match pick("opcredit_balance") {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(Value::Number(n)) => n.as_f64().map(|f| f.to_string()),
            _ => None,
        });
    Membership {
        has_token_plan: has,
        op_group_id: pick_str("op_group_id"),
        tier: pick_str("token_plan_tier"),
        expires_at: ends.filter(|n| *n > 0.0),
        balance,
    }
}

/// The account's plan and credits: its own workspace (type 0), then membership API.
pub async fn get_minimax_code_membership(
    site: &MinimaxSite,
    access: &str,
    user_id: &str,
) -> Result<Membership, Box<dyn std::error::Error + Send + Sync>> {
    let ws_body = json!({});
    let signed_ws = signed_account_request(
        site,
        "/matrix/api/v1/user/get_user_extra_info",
        access,
        Some(user_id),
        Some(&ws_body),
        now_ms(),
        local_tz_offset_sec(),
    );
    let ws_result = account_call(site, "/matrix/api/v1/user/get_user_extra_info", &signed_ws, "workspace").await;
    let env = match ws_result {
        Ok(env) => env,
        Err(err) => {
            if err.downcast_ref::<AccountRefused>().is_some() {
                return Err(err);
            }
            let body = json!({});
            let signed = signed_account_request(
                site,
                "/matrix/api/v1/commerce/get_membership_info",
                access,
                Some(user_id),
                Some(&body),
                now_ms(),
                local_tz_offset_sec(),
            );
            let membership_env =
                account_call(site, "/matrix/api/v1/commerce/get_membership_info", &signed, "membership").await?;
            return Ok(parse_membership(Some(&membership_env)));
        }
    };

    let list: Vec<Value> = if let Some(arr) = env.get("workspaces").and_then(|v| v.as_array()) {
        arr.clone()
    } else if let Some(arr) = env
        .get("data")
        .and_then(|d| d.get("workspaces"))
        .and_then(|v| v.as_array())
    {
        arr.clone()
    } else {
        Vec::new()
    };

    let mut ws_found: Option<(Value, Membership)> = None;
    for w in &list {
        if num(w.get("workspace_type")) != Some(0.0) {
            continue;
        }
        let id = match w.get("workspace_id") {
            Some(Value::Number(n)) if n.as_f64().map(|f| f >= 0.0).unwrap_or(false) => {
                w.get("workspace_id").cloned().unwrap_or(Value::Null)
            }
            _ => match str_field(Some(w), "workspace_id") {
                Some(s) => Value::String(s.to_string()),
                None => Value::Null,
            },
        };
        if !id.is_null() {
            ws_found = Some((id, parse_membership(Some(w))));
            break;
        }
    }

    let Some((ws_id, ws_membership)) = ws_found else {
        return Ok(Membership::default());
    };

    let body = json!({ "workspace_id": ws_id });
    let signed = signed_account_request(
        site,
        "/matrix/api/v1/commerce/get_membership_info",
        access,
        Some(user_id),
        Some(&body),
        now_ms(),
        local_tz_offset_sec(),
    );
    match account_call(site, "/matrix/api/v1/commerce/get_membership_info", &signed, "membership").await {
        Ok(env) => {
            let m = parse_membership(Some(&env));
            let has = if ws_membership.has_token_plan == Some(true) || m.has_token_plan == Some(true) {
                Some(true)
            } else if ws_membership.has_token_plan == Some(false) || m.has_token_plan == Some(false) {
                Some(false)
            } else {
                None
            };
            let op_group = if ws_membership.op_group_id.is_some() || m.op_group_id.is_some() {
                m.op_group_id.clone().or_else(|| ws_membership.op_group_id.clone())
            } else {
                None
            };
            Ok(Membership {
                op_group_id: op_group,
                has_token_plan: has,
                ..m.clone()
            })
        }
        Err(err) => {
            if err.downcast_ref::<AccountRefused>().is_some() {
                return Err(err);
            }
            Ok(ws_membership)
        }
    }
}

/// Satu window hasil `parsePlanWindows` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanWindow {
    pub name: String,
    pub used: f64,
    pub total: f64,
    pub remaining: f64,
    pub remaining_percentage: f64,
    pub reset_at: Option<String>,
}

/// Read the M Plan's rate windows from coding_plan/remains (plain Bearer).
pub async fn get_minimax_plan_windows(
    site: &MinimaxSite,
    access: &str,
    group: Option<&str>,
) -> Result<Vec<PlanWindow>, Box<dyn std::error::Error + Send + Sync>> {
    let url = format!("{}/v1/api/openplatform/coding_plan/remains", site.platform.trim_end_matches('/'));
    let client = reqwest::Client::new();
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .bearer_auth(access)
        .timeout(Duration::from_secs(15));
    if let Some(group) = group.filter(|g| !g.is_empty()) {
        req = req.header("X-Group-Id", group);
    }
    let res = req.send().await.map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
    })?;
    if !res.status().is_success() {
        return Err(Box::<dyn std::error::Error + Send + Sync>::from(format!(
            "M Plan: HTTP {}",
            res.status().as_u16()
        )));
    }
    let body: Option<Value> = res.json().await.ok();
    parse_plan_windows(body.as_ref())
}

/// Parse coding_plan/remains into windows. Melempar error persis asal untuk
/// base_resp code≠0 / tanpa plan (di Rust sebagai Err string).
pub fn parse_plan_windows(
    body: Option<&Value>,
) -> Result<Vec<PlanWindow>, Box<dyn std::error::Error + Send + Sync>> {
    let empty = Value::Object(serde_json::Map::new());
    let body = body.unwrap_or(&empty);
    if let Some(br) = obj(body.get("base_resp")) {
        if let Some(code) = num(br.get("status_code")) {
            if code != 0.0 {
                let message = str_field(Some(br), "status_msg")
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("MiniMax said {}", code as i64));
                return Err(Box::<dyn std::error::Error + Send + Sync>::from(message));
            }
        }
    }
    let has_br = obj(body.get("base_resp")).is_some();
    let remains = body.get("model_remains").and_then(|v| v.as_array());
    if !has_br && remains.is_none() {
        return Err(Box::<dyn std::error::Error + Send + Sync>::from(
            "no plan in the reply".to_string(),
        ));
    }

    let ms = |n: f64| if n < 1e12 { n * 1000.0 } else { n };
    let mut out = Vec::new();
    for k in remains.cloned().unwrap_or_default() {
        let name = k
            .get("model_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let zero = |v: Option<f64>| v == Some(0.0);
        if name.is_empty()
            || (num(k.get("current_interval_status")) == Some(3.0)
                && num(k.get("current_weekly_status")) == Some(3.0)
                && zero(num(k.get("current_interval_total_count")))
                && zero(num(k.get("current_weekly_total_count"))))
        {
            continue;
        }
        let general = name.to_lowercase() == "general";
        let windows = [
            (
                num(k.get("current_interval_remaining_percent")),
                num(k.get("current_interval_status")).unwrap_or(0.0),
                num(k.get("start_time")).unwrap_or(0.0),
                num(k.get("end_time")).unwrap_or(0.0),
                false,
            ),
            (
                num(k.get("current_weekly_remaining_percent")),
                num(k.get("current_weekly_status")).unwrap_or(0.0),
                num(k.get("weekly_start_time")).unwrap_or(0.0),
                num(k.get("weekly_end_time")).unwrap_or(0.0),
                true,
            ),
        ];
        for (left, status, start, end, week) in windows {
            if status == 3.0 || (left.is_none() && status != 2.0) {
                continue;
            }
            let left = if status == 2.0 {
                0.0
            } else {
                left.unwrap_or(0.0).clamp(0.0, 100.0)
            };
            let mut span = 0.0;
            if start > 0.0 && end > start {
                span = ms(end) - ms(start);
            } else if week {
                span = 7.0 * 86400_000.0;
            }
            let label = if week {
                "7 days".to_string()
            } else if span > 86400_000.0 && (span % 86400_000.0) == 0.0 {
                format!("{} days", (span / 86400_000.0) as i64)
            } else if span >= 3600_000.0 && (span % 3600_000.0) == 0.0 {
                format!("{} hours", (span / 3600_000.0) as i64)
            } else if span > 0.0 {
                format!("{} minutes", (span / 60_000.0).floor() as i64)
            } else {
                "Allowance".to_string()
            };
            let window_name = if general {
                label
            } else {
                format!(
                    "{} · {}",
                    capitalize_first(&name),
                    label
                )
            };
            out.push(PlanWindow {
                name: window_name,
                used: 100.0 - left,
                total: 100.0,
                remaining: left,
                remaining_percentage: left,
                reset_at: if end > 0.0 {
                    Some(iso_from_epoch_ms(ms(end)))
                } else {
                    None
                },
            });
        }
    }
    Ok(out)
}

fn capitalize_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn iso_from_epoch_ms(ms: f64) -> String {
    let secs = (ms / 1000.0) as i64;
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
        .unwrap_or_default()
}

/// Usage handler (USAGE_HANDLERS shape): credits balance, plan, and M Plan
/// windows for one connection.
pub async fn get_minimax_code_usage(connection: &Value) -> Value {
    let provider = connection
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let site = minimax_site(&provider);

    let mut access = connection
        .get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if access.is_none() && is_lease_connection(Some(connection)) {
        match get_lease_token(Some(connection)).await {
            Ok(token) => access = Some(token.access_token),
            Err(_) => access = None,
        }
    }

    let (Some(site), Some(access)) = (site, access) else {
        return json!({ "message": format!("Usage API not implemented for {provider}") });
    };

    let result = async {
        let stored_user = connection
            .get("providerSpecificData")
            .and_then(|d| str_field(Some(d), "realUserID"))
            .map(str::to_string);
        let (who, user_id) = match &stored_user {
            Some(id) => (None, id.clone()),
            None => {
                let who = get_minimax_code_identity(&site, &access).await?;
                let id = who.real_user_id.clone();
                (Some(who), id)
            }
        };
        let membership = get_minimax_code_membership(&site, &access, &user_id).await?;

        let mut quotas: HashMap<String, Value> = HashMap::new();
        if let Some(balance) = &membership.balance {
            let n: f64 = balance.parse().unwrap_or(0.0);
            quotas.insert(
                "Credits".to_string(),
                json!({
                    "used": 0,
                    "total": if n.is_finite() { n } else { 0.0 },
                    "isCreditBalance": true,
                    "currency": "credits",
                }),
            );
        }
        if membership.has_token_plan == Some(true) {
            if let Some(group) = &membership.op_group_id {
                match get_minimax_plan_windows(&site, &access, Some(group)).await {
                    Ok(windows) => {
                        for w in windows {
                            quotas.insert(
                                w.name.clone(),
                                json!({
                                    "name": w.name,
                                    "used": w.used,
                                    "total": w.total,
                                    "remaining": w.remaining,
                                    "remainingPercentage": w.remaining_percentage,
                                    "resetAt": w.reset_at,
                                }),
                            );
                        }
                    }
                    Err(err) => {
                        quotas.insert(
                            "M Plan windows".to_string(),
                            json!({
                                "name": "M Plan windows",
                                "used": 0,
                                "total": 0,
                                "resetAt": Value::Null,
                                "message": err.to_string(),
                            }),
                        );
                    }
                }
            }
        }
        if quotas.is_empty() {
            quotas.insert(
                "Plan".to_string(),
                json!({
                    "name": "Plan",
                    "used": 0,
                    "total": 0,
                    "resetAt": Value::Null,
                    "message": if membership.has_token_plan == Some(false) {
                        "Free account (no M Plan)"
                    } else {
                        "No usage data returned"
                    },
                }),
            );
        }

        let plan = if membership.has_token_plan == Some(true) {
            match &membership.tier {
                Some(tier) => format!("M Plan {tier}"),
                None => "M Plan".to_string(),
            }
        } else {
            "Free".to_string()
        };
        let user = who
            .as_ref()
            .and_then(|w| w.email.clone().or_else(|| w.name.clone()))
            .or_else(|| stored_user.clone())
            .unwrap_or(user_id);

        let mut out = json!({
            "plan": plan,
            "user": user,
        });
        if let Some(expires) = membership.expires_at.filter(|n| *n > 0.0) {
            let ms = if expires < 1e12 { expires * 1000.0 } else { expires };
            out["planExpiresAt"] = Value::String(iso_from_epoch_ms(ms));
        }
        out["quotas"] = Value::Object(quotas.into_iter().collect());
        Ok::<Value, Box<dyn std::error::Error + Send + Sync>>(out)
    }
    .await;

    match result {
        Ok(value) => value,
        Err(err) => {
            if let Some(refused) = err.downcast_ref::<AccountRefused>() {
                json!({
                    "message": format!(
                        "MiniMax Code sign-in expired — unauthorized, please re-authorize ({})",
                        refused.0
                    )
                })
            } else {
                json!({ "message": err.to_string() })
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/minimaxCodeUsage.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_vectors() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex("The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }

    #[test]
    fn signing_and_parsing() {
        let site = minimax_site("minimax-code").unwrap();
        let signed = signed_account_request(&site, "/v1/api/user/info", "tok", None, None, 1700000000000, 0);
        assert_eq!(signed.method, "GET");
        assert!(signed.url.contains("user_id=0"));
        assert!(signed.headers.iter().any(|(k, v)| k == "yy" && v.len() == 32));
        assert!(signed.headers.iter().any(|(k, v)| k == "x-signature"));
        assert!(signed.headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer tok"));

        let m = parse_membership(Some(&json!({
            "data": {"has_token_plan": true, "op_credit_summary": {"total_remaining_amount": "42.5"}}
        })));
        assert_eq!(m.has_token_plan, Some(true));
        assert_eq!(m.balance.as_deref(), Some("42.5"));

        let windows = parse_plan_windows(Some(&json!({
            "base_resp": {"status_code": 0},
            "model_remains": [{
                "model_name": "General",
                "current_interval_remaining_percent": 80,
                "current_interval_status": 1,
                "current_interval_total_count": 100,
                "start_time": 1700000000,
                "end_time": 1700086400,
                "current_weekly_status": 3,
                "current_weekly_total_count": 0
            }]
        })))
        .unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].used, 20.0);
        assert_eq!(windows[0].remaining, 80.0);
        assert!(windows[0].reset_at.is_some());

        assert!(parse_plan_windows(Some(&json!({"base_resp": {"status_code": 5, "status_msg": "bad"}}))).is_err());
        assert!(parse_plan_windows(None).is_err());
    }
}
