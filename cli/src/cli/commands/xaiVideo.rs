//! Port dari 9router `cli/src/cli/commands/xaiVideo.js` v0.5.123.
//!
//! Kontrak 9router-rs: port gateway default project 20228 (upstream 20128). Endpoint nyata:
//! `POST /v1/videos/generations`, `GET /v1/videos/{request_id}`. Token dan
//! header Authorization tidak pernah dicetak.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine;
use reqwest::header::{ACCEPT, AUTHORIZATION};
use serde_json::{json, Value};

pub fn module_name() -> &'static str {
    "cli/src/cli/commands/xaiVideo.js"
}

pub const DEFAULT_PORT: u16 = crate::DEFAULT_PORT;
pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_MODEL: &str = "xai/grok-imagine-video";
pub const DEFAULT_TIMEOUT_SEC: u64 = 600;
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 5000;

const TERMINAL_STATUSES: &[&str] = &[
    "done",
    "failed",
    "completed",
    "error",
    "expired",
    "cancelled",
];
const FAILED_STATUSES: &[&str] = &["failed", "error", "expired", "cancelled"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XaiVideoArgs {
    pub prompt: Option<String>,
    pub output: String,
    pub model: String,
    pub duration: Option<i64>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub image: Option<String>,
    pub timeout_sec: u64,
    pub port: u16,
    pub host: String,
    pub api_key: Option<String>,
    pub poll_interval_ms: u64,
    pub help: bool,
}

impl Default for XaiVideoArgs {
    fn default() -> Self {
        Self {
            prompt: None,
            output: "video.mp4".into(),
            model: DEFAULT_MODEL.into(),
            duration: None,
            aspect_ratio: None,
            resolution: None,
            image: None,
            timeout_sec: DEFAULT_TIMEOUT_SEC,
            port: DEFAULT_PORT,
            host: DEFAULT_HOST.into(),
            api_key: std::env::var("NINE_ROUTER_API_KEY")
                .ok()
                .filter(|s| !s.is_empty()),
            poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
            help: false,
        }
    }
}

fn help_text() -> String {
    format!(
        "\nUsage: 9router-rs xai video --prompt \"...\" [options]\n\nGenerate a Grok Imagine video via your local 9router-rs gateway\n(requires a connected xAI account — Grok Build OAuth or API key).\n\nOptions:\n  --prompt <text>         Video description (required)\n  --output <file>         Output MP4 path (default: video.mp4)\n  --model <id>            Model (default: {DEFAULT_MODEL})\n  --duration <seconds>    Video duration\n  --aspect-ratio <ratio>  e.g. 16:9, 9:16, 1:1\n  --resolution <res>      480p | 720p | 1080p\n  --image <path-or-url>   Image input for image-to-video\n  --timeout <seconds>     Max wait for the job (default: {DEFAULT_TIMEOUT_SEC})\n  --port <port>           Gateway port (default: {DEFAULT_PORT})\n  --host <host>           Gateway host (default: {DEFAULT_HOST})\n  --api-key <key>         9router-rs API key (or env NINE_ROUTER_API_KEY)\n  -h, --help              Show this help\n"
    )
}

pub fn sanitize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(start) = rest.to_ascii_lowercase().find("bearer") else {
            out.push_str(rest);
            break;
        };
        let mut token_start = start + "bearer".len();
        let bytes = rest.as_bytes();
        let space_start = token_start;
        while token_start < bytes.len()
            && (bytes[token_start] == b' ' || bytes[token_start] == b'\t')
        {
            token_start += 1;
        }
        if token_start == space_start || token_start >= bytes.len() {
            out.push_str(&rest[..start + 1]);
            rest = &rest[start + 1..];
            continue;
        }
        let mut token_end = token_start;
        while token_end < bytes.len() {
            let b = bytes[token_end];
            if b.is_ascii_alphanumeric()
                || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')
            {
                token_end += 1;
            } else {
                break;
            }
        }
        if token_end - token_start >= 8 {
            out.push_str(&rest[..start]);
            out.push_str("Bearer [redacted]");
            rest = &rest[token_end..];
        } else {
            out.push_str(&rest[..token_end]);
            rest = &rest[token_end..];
        }
    }
    out
}

pub fn parse_args(argv: &[String]) -> Result<XaiVideoArgs, String> {
    let mut opts = XaiVideoArgs::default();
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].clone();
        let next = |i: &mut usize| -> Option<String> {
            let value = argv.get(*i + 1).cloned();
            if value.is_some() {
                *i += 1;
            }
            value
        };
        match a.as_str() {
            "--prompt" => opts.prompt = next(&mut i),
            "--output" | "-o" => opts.output = next(&mut i).unwrap_or_default(),
            "--model" => opts.model = next(&mut i).unwrap_or_default(),
            "--duration" => opts.duration = next(&mut i).and_then(|v| v.parse::<i64>().ok()),
            "--aspect-ratio" => opts.aspect_ratio = next(&mut i),
            "--resolution" => opts.resolution = next(&mut i),
            "--image" => opts.image = next(&mut i),
            "--timeout" => {
                opts.timeout_sec = next(&mut i)
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v != 0)
                    .unwrap_or(DEFAULT_TIMEOUT_SEC);
            }
            "--port" | "-p" => {
                opts.port = next(&mut i)
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|v| *v != 0)
                    .unwrap_or(DEFAULT_PORT);
            }
            "--host" | "-H" => {
                opts.host = next(&mut i)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| DEFAULT_HOST.to_string())
            }
            "--api-key" => opts.api_key = next(&mut i),
            "--poll-interval-ms" => {
                opts.poll_interval_ms = next(&mut i)
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v != 0)
                    .unwrap_or(DEFAULT_POLL_INTERVAL_MS);
            }
            "-h" | "--help" => opts.help = true,
            _ => return Err(format!("Unknown option: {a}")),
        }
        i += 1;
    }
    Ok(opts)
}

pub fn image_input_to_url(input: &str) -> Result<String, String> {
    let lower = input.to_ascii_lowercase();
    if lower.starts_with("https:") || lower.starts_with("http:") || lower.starts_with("data:") {
        return Ok(input.to_string());
    }
    let bytes = std::fs::read(input)
        .map_err(|e| format!("Cannot read image {}: {e}", Path::new(input).display()))?;
    let ext = Path::new(input)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn gateway_base(host: &str, port: u16) -> String {
    format!("http://{host}:{port}")
}

struct GatewayResponse {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: Value,
    raw: String,
}

async fn gateway_request(
    client: &reqwest::Client,
    host: &str,
    port: u16,
    api_key: Option<&str>,
    connection_id: Option<&str>,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<GatewayResponse, String> {
    let url = format!("{}{path}", gateway_base(host, port));
    let mut builder = client
        .request(method, &url)
        .header(ACCEPT, "application/json");
    if let Some(api_key) = api_key.filter(|s| !s.is_empty()) {
        builder = builder.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }
    if let Some(connection_id) = connection_id.filter(|s| !s.is_empty()) {
        builder = builder.header("x-connection-id", connection_id);
    }
    if let Some(body) = body {
        builder = builder.json(&body);
    }
    let response = builder.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let raw = response.text().await.unwrap_or_default();
    let parsed = serde_json::from_str(&raw).unwrap_or(Value::Null);
    Ok(GatewayResponse {
        status,
        headers,
        body: parsed,
        raw,
    })
}

async fn poll_until_done(
    client: &reqwest::Client,
    opts: &XaiVideoArgs,
    request_id: &str,
    connection_id: Option<&str>,
) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(opts.timeout_sec);
    let mut last_line = String::new();
    loop {
        if Instant::now() > deadline {
            return Err(format!(
                "Timed out after {}s waiting for video job {request_id}",
                opts.timeout_sec
            ));
        }
        let encoded = urlencoding_path_segment(request_id);
        let res = gateway_request(
            client,
            &opts.host,
            opts.port,
            opts.api_key.as_deref(),
            connection_id,
            reqwest::Method::GET,
            &format!("/v1/videos/{encoded}"),
            None,
        )
        .await?;
        if res.status == 200 && res.body.is_object() {
            let status = res
                .body
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let label = if status.is_empty() {
                "pending".to_string()
            } else {
                status.clone()
            };
            let progress = res.body.get("progress").and_then(Value::as_f64);
            let line = match progress {
                Some(value) if value.is_finite() => format!("⏳ {label} {value}%"),
                _ => format!("⏳ {label}"),
            };
            if line != last_line {
                print!("{line}\n");
                let _ = io::stdout().flush();
                last_line = line;
            }
            if FAILED_STATUSES.contains(&status.as_str()) {
                let msg = res
                    .body
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .or_else(|| res.body.get("error"))
                    .unwrap_or(&Value::Null);
                let text = msg
                    .as_str()
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| msg.to_string());
                return Err(format!("Job {request_id} failed: {}", sanitize_text(&text)));
            }
            if TERMINAL_STATUSES.contains(&status.as_str()) {
                return Ok(res.body);
            }
        } else if (400..500).contains(&res.status) && res.status != 429 {
            return Err(format!(
                "Polling failed (HTTP {}): {}",
                res.status,
                sanitize_text(&res.raw.chars().take(300).collect::<String>())
            ));
        }
        tokio::time::sleep(Duration::from_millis(opts.poll_interval_ms)).await;
    }
}

fn urlencoding_path_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

async fn download_to_file(
    client: &reqwest::Client,
    url: &str,
    output: &Path,
) -> Result<(), String> {
    let part = PathBuf::from(format!("{}.part", output.display()));
    let cleanup = |part: &PathBuf| {
        let _ = std::fs::remove_file(part);
    };
    let response = client.get(url).send().await.map_err(|e| {
        cleanup(&part);
        format!("Download failed: {e}")
    })?;
    if !response.status().is_success() {
        let status = response.status();
        cleanup(&part);
        return Err(format!("Download failed: HTTP {status}"));
    }
    let mut file = File::create(&part).map_err(|e| {
        cleanup(&part);
        e.to_string()
    })?;
    let bytes = response.bytes().await.map_err(|e| {
        cleanup(&part);
        e.to_string()
    })?;
    file.write_all(&bytes).map_err(|e| {
        cleanup(&part);
        e.to_string()
    })?;
    std::fs::rename(&part, output).map_err(|e| {
        cleanup(&part);
        e.to_string()
    })?;
    Ok(())
}

fn json_string(value: &Value) -> Option<String> {
    value.as_str().map(ToOwned::to_owned)
}

pub async fn run(argv: &[String]) -> i32 {
    let opts = match parse_args(argv) {
        Ok(opts) => opts,
        Err(e) => {
            eprintln!("❌ {e}");
            print!("{}", help_text());
            return 1;
        }
    };
    if opts.help {
        print!("{}", help_text());
        return 0;
    }
    let Some(prompt) = opts.prompt.clone().filter(|s| !s.is_empty()) else {
        eprintln!("❌ --prompt is required");
        print!("{}", help_text());
        return 1;
    };

    let client = match reqwest::Client::builder().build() {
        Ok(client) => client,
        Err(e) => {
            eprintln!("❌ {}", sanitize_text(&e.to_string()));
            return 1;
        }
    };

    let mut body = json!({"model": opts.model, "prompt": prompt});
    if let Some(duration) = opts.duration {
        if duration != 0 {
            body.as_object_mut()
                .expect("object")
                .insert("duration".into(), json!(duration));
        }
    }
    if let Some(aspect) = &opts.aspect_ratio {
        body.as_object_mut()
            .expect("object")
            .insert("aspect_ratio".into(), json!(aspect));
    }
    if let Some(resolution) = &opts.resolution {
        body.as_object_mut()
            .expect("object")
            .insert("resolution".into(), json!(resolution));
    }
    if let Some(image) = &opts.image {
        match image_input_to_url(image) {
            Ok(url) => {
                body.as_object_mut()
                    .expect("object")
                    .insert("image".into(), json!({"url": url}));
            }
            Err(e) => {
                eprintln!("❌ {}", sanitize_text(&e));
                return 1;
            }
        }
    }

    println!("🎬 Requesting video ({})…", opts.model);
    let create = match gateway_request(
        &client,
        &opts.host,
        opts.port,
        opts.api_key.as_deref(),
        None,
        reqwest::Method::POST,
        "/v1/videos/generations",
        Some(body),
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            eprintln!("❌ {}", sanitize_text(&e));
            return 1;
        }
    };
    let request_id = create
        .body
        .get("request_id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if create.status != 200 || request_id.is_none() {
        let detail = create
            .body
            .get("error")
            .and_then(|e| e.get("message"))
            .or_else(|| create.body.get("error"))
            .cloned()
            .unwrap_or(Value::Null);
        let text = json_string(&detail).unwrap_or_else(|| {
            if detail.is_null() {
                create.raw.clone()
            } else {
                detail.to_string()
            }
        });
        let shown = sanitize_text(&text).chars().take(500).collect::<String>();
        eprintln!("❌ Create failed: {shown}");
        if create.status == 400 && text.to_ascii_lowercase().contains("no credentials") {
            eprintln!("   Connect an xAI account first: dashboard → Providers → xAI (Grok).");
        }
        return 1;
    }
    let request_id = request_id.expect("checked");
    let connection_id = create
        .headers
        .get("x-9router-connection-id")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    println!("📋 Job accepted: {request_id}");

    let result = match poll_until_done(&client, &opts, &request_id, connection_id.as_deref()).await
    {
        Ok(value) => value,
        Err(e) => {
            eprintln!("❌ {}", sanitize_text(&e));
            return 1;
        }
    };
    let video_url = result
        .get("video")
        .and_then(|v| v.get("url"))
        .and_then(Value::as_str)
        .or_else(|| {
            result
                .get("video")
                .and_then(|v| v.get("file_output"))
                .and_then(|f| f.get("public_url"))
                .and_then(Value::as_str)
        })
        .map(ToOwned::to_owned);
    let Some(video_url) = video_url.filter(|s| !s.is_empty()) else {
        eprintln!("❌ Job finished but no video URL was returned");
        return 1;
    };
    println!("⬇️  Downloading…");
    if let Err(e) = download_to_file(&client, &video_url, Path::new(&opts.output)).await {
        eprintln!("❌ {}", sanitize_text(&e));
        return 1;
    }
    println!("✅ Saved {}", opts.output);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_defaults_and_flags() {
        let opts = parse_args(&["--prompt".into(), "a cat".into()]).unwrap();
        assert_eq!(opts.prompt.as_deref(), Some("a cat"));
        assert_eq!(opts.port, 20228);
        assert_eq!(opts.output, "video.mp4");
        assert_eq!(opts.model, DEFAULT_MODEL);
        let opts = parse_args(&[
            "--prompt".into(),
            "x".into(),
            "--port".into(),
            "9999".into(),
            "--host".into(),
            "0.0.0.0".into(),
            "--duration".into(),
            "5".into(),
            "--aspect-ratio".into(),
            "16:9".into(),
            "--resolution".into(),
            "720p".into(),
            "-o".into(),
            "out.mp4".into(),
        ])
        .unwrap();
        assert_eq!(opts.port, 9999);
        assert_eq!(opts.duration, Some(5));
        assert_eq!(opts.aspect_ratio.as_deref(), Some("16:9"));
        assert_eq!(opts.output, "out.mp4");
        assert!(parse_args(&["--nope".into()]).is_err());
    }

    #[test]
    fn sanitizes_bearer_tokens_only() {
        assert_eq!(
            sanitize_text("Bearer abcdefgh1234 rest"),
            "Bearer [redacted] rest"
        );
        assert_eq!(sanitize_text("bearer short"), "bearer short");
        assert_eq!(sanitize_text("no token here"), "no token here");
        assert_eq!(
            sanitize_text("Bearer abc.def-1234~+/="),
            "Bearer [redacted]"
        );
    }

    #[test]
    fn image_urls_pass_through_and_files_encode() {
        assert_eq!(
            image_input_to_url("https://example.com/a.png").unwrap(),
            "https://example.com/a.png"
        );
        assert_eq!(
            image_input_to_url("data:image/png;base64,AA==").unwrap(),
            "data:image/png;base64,AA=="
        );
        let dir = std::env::temp_dir().join(format!("9router-rs-xai-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("x.webp");
        std::fs::write(&file, [1, 2, 3]).unwrap();
        let url = image_input_to_url(file.to_str().unwrap()).unwrap();
        assert!(url.starts_with("data:image/webp;base64,"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
