//! Port POST /api/oauth/xiaomi-mimo/login/start (1:1 dari 9router).
//! Cookie sesi memakai `crate::stub_lib_mimoLoginSession::begin_session` +
//! `session_cookie_header_value` (nama `9r_mimo_login`, format v2 jar, Path=/)
//! agar parser status (`session_from_cookie_header`) cocok persis.
//! Probe proxy lokal (CONNECT) memakai TcpStream native.
use crate::AppState;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const API_UA: &str = "miNative PC/Normal Windows_NT/10.0.19045 SDKV/1.0.0 DEVT/PC DEVS/Windows APP/miaccount_desktop APPV/0.1.0";
const SSO_UA: &str = "MiClaw/1.0";
const LOCAL_PROXY_PORTS: &[u16] = &[10808, 10809, 7890, 7891, 1080, 1081, 8080, 8888];

fn upstream_base(region: &str) -> String {
    match region {
        "sgp" => "https://mimo-server-sgp.xiaomimimo.com".into(),
        "ams" => "https://mimo-server-ams.xiaomimimo.com".into(),
        "ru" => "https://mimo-server-ru.xiaomimimo.com".into(),
        "in" => "https://mimo-server-in.xiaomimimo.com".into(),
        _ => "https://mimo-server-cn.xiaomimimo.com".into(),
    }
}

async fn probe_local_proxy() -> Option<String> {
    for port in LOCAL_PROXY_PORTS {
        let addr = format!("127.0.0.1:{port}");
        let stream = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            tokio::net::TcpStream::connect(&addr),
        )
        .await;
        if let Ok(Ok(mut s)) = stream {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let req = format!(
                "CONNECT account.xiaomi.com:443 HTTP/1.1\r\nHost: account.xiaomi.com:443\r\n\r\n"
            );
            if s.write_all(req.as_bytes()).await.is_ok() {
                let mut buf = [0u8; 64];
                if let Ok(Ok(n)) =
                    tokio::time::timeout(std::time::Duration::from_millis(500), s.read(&mut buf))
                        .await
                {
                    let text = String::from_utf8_lossy(&buf[..n]);
                    if text.contains("200") || text.contains("202") {
                        return Some(format!("http://127.0.0.1:{port}"));
                    }
                }
            }
        }
    }
    None
}

pub async fn post(
    State(_s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut region = "cn".to_string();
    if let Some(r) = body.get("region").and_then(Value::as_str) {
        let r = r.to_lowercase();
        if ["cn", "sgp", "ams", "ru", "in"].contains(&r.as_str()) {
            region = r;
        }
    }
    let base = upstream_base(&region);
    let mut egress: Option<String> = None;
    let mut egress_source = "direct";
    if region != "cn" {
        if let Ok(env_proxy) = std::env::var("MIMO_LOGIN_PROXY") {
            if !env_proxy.trim().is_empty() {
                egress = Some(env_proxy.trim().to_string());
                egress_source = "env";
            }
        }
        if egress.is_none() {
            if let Some(found) = probe_local_proxy().await {
                egress = Some(found);
                egress_source = "local-probe";
            }
        }
    }
    let _ = egress_source;
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    let me_url = format!("{base}/api/user/xiaomi/me");
    let me_resp = match client
        .get(&me_url)
        .header("User-Agent", API_UA)
        .header("Accept", "text/html,application/json,*/*")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    let me_status = me_resp.status().as_u16();
    let sso_loc = me_resp
        .headers()
        .get("location")
        .and_then(|h| h.to_str().ok())
        .map(str::to_string);
    let Some(sso_loc) = sso_loc.filter(|l| l.contains("account.xiaomi.com")) else {
        return (StatusCode::BAD_GATEWAY, Json(json!({"error": format!("Unexpected me response ({me_status}) — no account redirect")}))).into_response();
    };
    let login_resp = match client
        .get(&sso_loc)
        .header("User-Agent", SSO_UA)
        .header("Accept", "text/html,application/json,*/*")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    let login_status = login_resp.status().as_u16();
    let Some(mut page_loc) = login_resp
        .headers()
        .get("location")
        .and_then(|h| h.to_str().ok())
        .map(str::to_string)
    else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({"error": format!("Unexpected serviceLogin response ({login_status})")})),
        )
            .into_response();
    };
    if page_loc.starts_with('/') {
        page_loc = format!("https://account.xiaomi.com{page_loc}");
    }
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost:20131")
        .to_string();
    let origin = format!("http://{host}");
    // ponytail: rewriteMimoBases penuh ada di modul privat — di sini path SPA
    // diambil apa adanya dari Location (path+query), origin proxy ditangani
    // koordinator di proxy.rs.
    let page_path = {
        let u = &page_loc;
        let after_host = u.split("//").nth(1).unwrap_or(u.as_ref());
        match after_host.find('/') {
            Some(i) => after_host[i..].to_string(),
            None => "/".to_string(),
        }
    };
    let state = uuid::Uuid::new_v4().to_string();
    // Cookie body must match mimoLoginSession's parser (v2.<b64url JSON jar>):
    // a bare `state|region` value decodes to expired in status. Reuse the
    // shared encoder so start/status agree on name (`9r_mimo_login`), body
    // format, Path=/ and Max-Age exactly.
    let mut sess = crate::stub_lib_mimoLoginSession::begin_session(&region);
    sess.state = state.clone();
    sess.proxy_url = egress.clone();
    let set_cookie = crate::stub_lib_mimoLoginSession::session_cookie_header_value(&sess);
    let mut resp = (
        StatusCode::OK,
        Json(json!({"success": true, "state": state, "pageUrl": page_path, "region": region})),
    )
        .into_response();
    resp.headers_mut()
        .insert("set-cookie", set_cookie.parse().unwrap());
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mimo_start_bases() {
        assert!(upstream_base("cn").contains("mimo-server-cn"));
        assert!(upstream_base("sgp").contains("sgp"));
    }
}
