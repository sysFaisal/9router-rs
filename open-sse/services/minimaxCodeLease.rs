//! ponytail: port dari 9router `open-sse/services/minimaxCodeLease.js`
//!
//! Auth-lease client for the MiniMax Code desktop broker, plus the
//! in-process lease cache. Wire protocol: each request/response is a JSON
//! payload prefixed with a 4-byte big-endian length, carried over a local
//! named pipe (Windows) or a unix domain socket next to the desktop app's
//! data dir.
//!
//! ponytail: socket IPC sungguhan (`net.connect`/named pipe) diport sebagai
//! seam [`LeaseTransport`] async; implementor default menjalankan koneksi
//! unix socket sungguhan di Unix (`tokio::net::UnixStream`) dan named pipe
//! sungguhan di Windows (interprocess; path penuh `\\.\pipe\...` diteruskan
//! ke `to_fs_name::<NamedPipe>()` tanpa strip prefix), gagal fail-closed
//! hanya di platform lain. Codec frame, validasi capability (43 char,
//! tanpa regex crate), resolusi endpoint/data-dir, dan lease cache
//! single-flight persis asal.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const AUTH_LEASE_PROTOCOL_VERSION: u32 = 1;
pub const AUTH_LEASE_MAX_FRAME_BYTES: usize = 64 * 1024;
pub const AUTH_LEASE_MAX_MIN_VALIDITY_MS: u64 = 5 * 60 * 1000;

const SOCKET_FILE: &str = "mcode-auth-lease-v1.sock";
const CAPABILITY_FILE: &str = "mcode-auth-lease-v1.cap";
const WINDOWS_PIPE_PREFIX: &str = r"\\.\pipe\mcode-auth-lease-";

/// `DEFAULT_MCODE_DATA_DIR` asal: `~/.minimax`.
pub fn default_mcode_data_dir() -> PathBuf {
    home_dir().join(".minimax")
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `ERROR_MESSAGES` asal.
pub fn lease_error_message(code: &str) -> Option<&'static str> {
    match code {
        "AUTH_REQUIRED" => Some("Desktop authentication is required."),
        "BROKER_UNAVAILABLE" => Some("Desktop authentication integration is unavailable."),
        "CAPABILITY_REJECTED" => Some("Desktop authentication capability was rejected."),
        "PROTOCOL_MISMATCH" => Some("Desktop authentication protocol is incompatible."),
        "INVALID_REQUEST" => Some("Desktop authentication request is invalid."),
        "INTERNAL_ERROR" => Some("Desktop authentication request failed."),
        _ => None,
    }
}

/// `class AuthLeaseError extends Error` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthLeaseError {
    pub code: String,
    pub message: String,
}

impl AuthLeaseError {
    pub fn new(code: &str, message: Option<&str>) -> Self {
        AuthLeaseError {
            code: code.to_string(),
            message: message
                .map(str::to_string)
                .or_else(|| lease_error_message(code).map(str::to_string))
                .unwrap_or_else(|| "auth lease failed".to_string()),
        }
    }

    fn broker_unavailable(detail: String) -> Self {
        AuthLeaseError::new("BROKER_UNAVAILABLE", Some(&detail))
    }
}

impl std::fmt::Display for AuthLeaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AuthLeaseError {}

/// `isLeaseConnection(credentials)` asal.
pub fn is_lease_connection(credentials: Option<&Value>) -> bool {
    credentials.and_then(|c| c.get("authType")).and_then(|v| v.as_str()) == Some("mcode-lease")
}

/// `resolveMcodeDataDir(credentials)` asal (override → env → default).
pub fn resolve_mcode_data_dir(credentials: Option<&Value>) -> PathBuf {
    if let Some(override_dir) = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("mcodeDataDir"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        return absolutize(Path::new(override_dir.trim()));
    }
    if let Ok(env) = std::env::var("MINIMAX_DESKTOP_DATA_DIR") {
        if !env.trim().is_empty() {
            return absolutize(Path::new(env.trim()));
        }
    }
    default_mcode_data_dir()
}

/// `path.resolve` asal (absolutkan terhadap cwd bila relatif).
fn absolutize(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_default()
            .join(path)
    }
}

/// Hasil `resolveLeaseEndpoint` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaseEndpoint {
    pub transport: &'static str, // "pipe" | "unix"
    pub endpoint: String,
    pub capability_file: PathBuf,
}

/// `resolveLeaseEndpoint(dataDir, platform)` asal. Windows:
/// pipe dinamai dari data dir yang dinormalisasi + lowercase hash sha256
/// (16 hex pertama). Path win32 diport dengan normalisasi string yang
/// setara untuk separator `\` (tanpa crate path-absolut tambahan).
pub fn resolve_lease_endpoint(
    data_dir: &Path,
    platform: &str,
) -> Result<LeaseEndpoint, AuthLeaseError> {
    if platform == "win32" {
        let raw = data_dir.to_string_lossy().replace('/', "\\");
        if !is_windows_absolute(&raw) {
            return Err(AuthLeaseError::new(
                "INVALID_REQUEST",
                Some("dataDir must be an absolute path on Windows."),
            ));
        }
        let canonical = normalize_windows_path(&raw).trim_end_matches('\\').to_string();
        let digest = sha256_hex(canonical.to_lowercase().as_bytes());
        return Ok(LeaseEndpoint {
            transport: "pipe",
            endpoint: format!("{WINDOWS_PIPE_PREFIX}{}", &digest[..16]),
            capability_file: PathBuf::from(windows_join(&canonical, "run")).join(CAPABILITY_FILE),
        });
    }
    if !data_dir.is_absolute() {
        return Err(AuthLeaseError::new(
            "INVALID_REQUEST",
            Some("dataDir must be an absolute path."),
        ));
    }
    let canonical = normalize_unix_path(data_dir);
    Ok(LeaseEndpoint {
        transport: "unix",
        endpoint: canonical.join("run").join(SOCKET_FILE).to_string_lossy().to_string(),
        capability_file: canonical.join("run").join(CAPABILITY_FILE),
    })
}

fn is_windows_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || path.starts_with(r"\\")
}

fn windows_join(base: &str, segment: &str) -> String {
    format!("{base}\\{segment}")
}

/// `path.win32.normalize` setara untuk kasus capability path (collapse
/// `\\`, `.`/`..` sederhana; bawaan asal untuk path absolut bersih).
fn normalize_windows_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for segment in path.split('\\') {
        match segment {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    let joined = out.join("\\");
    if path.starts_with(r"\\") {
        format!(r"\\{joined}")
    } else if path.len() >= 2 && path.as_bytes()[1] == b':' {
        format!("{}\\{}", &path[..2], joined[2.min(joined.len())..].trim_start_matches('\\'))
            .replace("\\\\", "\\")
    } else {
        joined
    }
}

fn normalize_unix_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
            Component::Prefix(_) => {}
        }
    }
    out
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_valid_capability(cap: &str) -> bool {
    // /^[A-Za-z0-9_-]{43}$/ asal.
    cap.len() == 43
        && cap
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `readCapability(dataDir)` asal.
pub fn read_capability(data_dir: &Path) -> Result<String, AuthLeaseError> {
    let endpoint = resolve_lease_endpoint(data_dir, std::env::consts::OS)?;
    let capability_file = endpoint.capability_file;
    let content = std::fs::read_to_string(&capability_file).map_err(|error| {
        AuthLeaseError::broker_unavailable(format!(
            "Cannot read capability file {}. Is the MiniMax Code desktop app installed and logged in on this machine? ({})",
            capability_file.display(),
            error_kind_name(&error)
        ))
    })?;
    let cap = content.trim().to_string();
    if !is_valid_capability(&cap) {
        return Err(AuthLeaseError::broker_unavailable(
            "Capability file has unexpected content.".to_string(),
        ));
    }
    Ok(cap)
}

fn error_kind_name(error: &std::io::Error) -> String {
    // error?.code ?? error?.message asal: Node code (ENOENT…) tidak punya
    // padanan stabil di Rust; pakai kind debug.
    format!("{:?}", error.kind())
}

/// `encodeFrame(value)` asal: prefix u32 BE + JSON payload.
pub fn encode_frame(value: &Value) -> Result<Vec<u8>, AuthLeaseError> {
    let payload = serde_json::to_vec(value)
        .map_err(|_| AuthLeaseError::new("INVALID_REQUEST", Some("Frame payload out of bounds.")))?;
    if payload.is_empty() || payload.len() > AUTH_LEASE_MAX_FRAME_BYTES {
        return Err(AuthLeaseError::new(
            "INVALID_REQUEST",
            Some("Frame payload out of bounds."),
        ));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// `class FrameDecoder` asal.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        FrameDecoder { buffer: Vec::new() }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Value>, AuthLeaseError> {
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while self.buffer.len() >= 4 {
            let payload_length = u32::from_be_bytes([
                self.buffer[0],
                self.buffer[1],
                self.buffer[2],
                self.buffer[3],
            ]) as usize;
            if payload_length == 0 || payload_length > AUTH_LEASE_MAX_FRAME_BYTES {
                return Err(AuthLeaseError::new(
                    "PROTOCOL_MISMATCH",
                    Some("Broker sent an invalid frame length."),
                ));
            }
            let frame_length = 4 + payload_length;
            if self.buffer.len() < frame_length {
                return Ok(frames);
            }
            let payload: Vec<u8> = self.buffer.drain(..frame_length).collect();
            let value: Value = serde_json::from_slice(&payload[4..]).map_err(|_| {
                AuthLeaseError::new("PROTOCOL_MISMATCH", Some("Broker sent a non-JSON frame."))
            })?;
            frames.push(value);
        }
        Ok(frames)
    }
}

fn assert_ok(response: &Value) -> Result<Value, AuthLeaseError> {
    if response.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        return Ok(response.clone());
    }
    let code = match (
        response.get("ok").and_then(|v| v.as_bool()),
        response.get("error").and_then(|e| e.get("code")).and_then(|v| v.as_str()),
    ) {
        (Some(false), Some(code)) if lease_error_message(code).is_some() => code.to_string(),
        _ => "INTERNAL_ERROR".to_string(),
    };
    Err(AuthLeaseError::new(&code, None))
}

type SendFuture = Pin<Box<dyn Future<Output = Result<Value, AuthLeaseError>> + Send>>;

/// Seam transport broker (padanan `sendRequest` + `net.connect` asal).
pub trait LeaseTransport: Send + Sync {
    fn send_request(&self, endpoint: &LeaseEndpoint, request: &Value, timeout_ms: u64) -> SendFuture;
}

/// Transport default: Unix socket sungguhan di Unix, named pipe sungguhan
/// di Windows (interprocess); platform lain fail-closed BROKER_UNAVAILABLE.
#[derive(Debug, Default)]
pub struct DefaultLeaseTransport;

impl LeaseTransport for DefaultLeaseTransport {
    fn send_request(&self, endpoint: &LeaseEndpoint, request: &Value, timeout_ms: u64) -> SendFuture {
        let endpoint = endpoint.clone();
        let request = request.clone();
        Box::pin(async move { send_request_default(&endpoint, &request, timeout_ms).await })
    }
}

/// Kirim frame lalu baca satu frame balasan; dipakai cabang unix dan
/// windows. Write tidak diberi timeout dan loop read diberi timeout
/// terpisah, persis cabang unix asal. Pesan error hanya memuat endpoint
/// dan error koneksi — capability/payload frame tidak pernah masuk log.
#[cfg(any(unix, windows))]
async fn exchange<S>(
    mut stream: S,
    endpoint: &str,
    frame: &[u8],
    timeout_ms: u64,
) -> Result<Value, AuthLeaseError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    if stream.write_all(frame).await.is_err() {
        return Err(AuthLeaseError::broker_unavailable(
            "Broker closed the connection early.".to_string(),
        ));
    }
    let send = async {
        let mut decoder = FrameDecoder::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = stream.read(&mut buf).await.map_err(|err| {
                AuthLeaseError::broker_unavailable(format!(
                    "Cannot reach auth broker at {}: {}. Is the MiniMax Code desktop app running?",
                    endpoint, err
                ))
            })?;
            if n == 0 {
                return Err(AuthLeaseError::broker_unavailable(
                    "Broker closed the connection early.".to_string(),
                ));
            }
            let frames = decoder.push(&buf[..n])?;
            if let Some(first) = frames.into_iter().next() {
                return Ok(first);
            }
        }
    };
    match tokio::time::timeout(Duration::from_millis(timeout_ms), send).await {
        Ok(result) => result,
        Err(_) => Err(AuthLeaseError::broker_unavailable(format!(
            "Broker did not respond within {timeout_ms}ms."
        ))),
    }
}

async fn send_request_default(
    endpoint: &LeaseEndpoint,
    request: &Value,
    timeout_ms: u64,
) -> Result<Value, AuthLeaseError> {
    #[cfg(unix)]
    {
        let frame = encode_frame(request)?;
        let connect = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            tokio::net::UnixStream::connect(&endpoint.endpoint),
        )
        .await;
        let stream = match connect {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => {
                return Err(AuthLeaseError::broker_unavailable(format!(
                    "Cannot reach auth broker at {}: {}. Is the MiniMax Code desktop app running?",
                    endpoint.endpoint, err
                )));
            }
            Err(_) => {
                return Err(AuthLeaseError::broker_unavailable(format!(
                    "Broker did not respond within {timeout_ms}ms."
                )));
            }
        };
        exchange(stream, &endpoint.endpoint, &frame, timeout_ms).await
    }
    #[cfg(windows)]
    {
        // prelude membawa trait `Stream::connect` dan `ToFsName` dalam scope.
        use interprocess::local_socket::tokio::prelude::*;
        use interprocess::local_socket::tokio::Stream as PipeStream;
        use interprocess::os::windows::local_socket::NamedPipe;
        let frame = encode_frame(request)?;
        // Endpoint sudah path penuh `\\.\pipe\mcode-auth-lease-<hash>`;
        // interprocess menerimanya apa adanya sebagai fs-name
        // (docs `Name`: `r"\\.\pipe\example".to_fs_name::<NamedPipe>()`),
        // tanpa strip prefix `\\.\pipe\`.
        let name = match endpoint.endpoint.as_str().to_fs_name::<NamedPipe>() {
            Ok(name) => name,
            Err(err) => {
                return Err(AuthLeaseError::broker_unavailable(format!(
                    "Cannot reach auth broker at {}: {}. Is the MiniMax Code desktop app running?",
                    endpoint.endpoint, err
                )));
            }
        };
        let connect = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            PipeStream::connect(name),
        )
        .await;
        let stream = match connect {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => {
                return Err(AuthLeaseError::broker_unavailable(format!(
                    "Cannot reach auth broker at {}: {}. Is the MiniMax Code desktop app running?",
                    endpoint.endpoint, err
                )));
            }
            Err(_) => {
                return Err(AuthLeaseError::broker_unavailable(format!(
                    "Broker did not respond within {timeout_ms}ms."
                )));
            }
        };
        exchange(stream, &endpoint.endpoint, &frame, timeout_ms).await
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (endpoint, request, timeout_ms);
        Err(AuthLeaseError::broker_unavailable(format!(
            "Cannot reach auth broker at {}: named pipe transport is unavailable in this build. Is the MiniMax Code desktop app running?",
            endpoint.endpoint
        )))
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `requestStatus(dataDir, timeoutMs)` asal.
pub async fn request_status(
    data_dir: &Path,
    timeout_ms: Option<u64>,
) -> Result<Value, AuthLeaseError> {
    request_status_with(data_dir, timeout_ms, &DefaultLeaseTransport).await
}

pub async fn request_status_with(
    data_dir: &Path,
    timeout_ms: Option<u64>,
    transport: &dyn LeaseTransport,
) -> Result<Value, AuthLeaseError> {
    let endpoint = resolve_lease_endpoint(data_dir, std::env::consts::OS)?;
    let capability = read_capability(data_dir)?;
    let response = transport
        .send_request(
            &endpoint,
            &json!({
                "version": AUTH_LEASE_PROTOCOL_VERSION,
                "requestId": format!("9r-status-{}", base36(now_ms())),
                "capability": capability,
                "method": "status",
            }),
            timeout_ms.unwrap_or(5000),
        )
        .await?;
    let result = assert_ok(&response)?;
    Ok(json!({
        "status": result.get("result").and_then(|r| r.get("status")).cloned().unwrap_or(Value::Null),
        "generation": result.get("result").and_then(|r| r.get("generation")).cloned().unwrap_or(Value::Null),
        "expiresAtMs": result.get("result").and_then(|r| r.get("expiresAtMs")).cloned().unwrap_or(Value::Null),
    }))
}

/// `requestLease(dataDir, minValidityMs, timeoutMs)` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct LeasedToken {
    pub access_token: String,
    pub expires_at_ms: i64,
    pub generation: i64,
}

pub async fn request_lease(
    data_dir: &Path,
    min_validity_ms: Option<u64>,
) -> Result<LeasedToken, AuthLeaseError> {
    request_lease_with(data_dir, min_validity_ms, &DefaultLeaseTransport).await
}

pub async fn request_lease_with(
    data_dir: &Path,
    min_validity_ms: Option<u64>,
    transport: &dyn LeaseTransport,
) -> Result<LeasedToken, AuthLeaseError> {
    let endpoint = resolve_lease_endpoint(data_dir, std::env::consts::OS)?;
    let capability = read_capability(data_dir)?;
    let clamped = min_validity_ms
        .unwrap_or(AUTH_LEASE_MAX_MIN_VALIDITY_MS)
        .min(AUTH_LEASE_MAX_MIN_VALIDITY_MS);
    let response = transport
        .send_request(
            &endpoint,
            &json!({
                "version": AUTH_LEASE_PROTOCOL_VERSION,
                "requestId": format!("9r-lease-{}", base36(now_ms())),
                "capability": capability,
                "method": "lease",
                "minValidityMs": clamped,
            }),
            10_000,
        )
        .await?;
    let ok = assert_ok(&response)?;
    let result = ok.get("result").cloned().unwrap_or(Value::Null);
    Ok(LeasedToken {
        access_token: result
            .get("accessToken")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        expires_at_ms: result
            .get("expiresAtMs")
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
            .unwrap_or(0),
        generation: result
            .get("generation")
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
            .unwrap_or(0),
    })
}

fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let mut out = String::new();
    while n > 0 {
        let digit = (n % 36) as u32;
        out.push(std::char::from_digit(digit, 36).unwrap_or('0'));
        n /= 36;
    }
    out.chars().rev().collect()
}

/// `REFRESH_MARGIN_MS` asal.
pub const REFRESH_MARGIN_MS: u64 = 60 * 1000;

type LeaseFuture = Pin<Box<dyn Future<Output = Result<LeasedToken, AuthLeaseError>> + Send>>;

/// Seam lease fn untuk `createTokenManager` asal.
pub trait LeaseFn: Send + Sync {
    fn request_lease(&self, data_dir: &Path, min_validity_ms: u64) -> LeaseFuture;
}

/// Token manager: cache + single-flight in-process (padanan
/// `createTokenManager` asal).
pub struct TokenManager {
    cached: Mutex<Option<LeasedToken>>,
    inflight: Mutex<Option<Arc<tokio::sync::OnceCell<Result<LeasedToken, AuthLeaseError>>>>>,
}

impl TokenManager {
    pub fn new() -> Self {
        TokenManager {
            cached: Mutex::new(None),
            inflight: Mutex::new(None),
        }
    }

    pub async fn get_token(&self, data_dir: &Path, lease: &dyn LeaseFn) -> Result<LeasedToken, AuthLeaseError> {
        {
            let guard = self.cached.lock().unwrap();
            if let Some(cached) = guard.as_ref() {
                let remaining = cached.expires_at_ms.saturating_sub(now_ms() as i64);
                if remaining > REFRESH_MARGIN_MS as i64 {
                    return Ok(cached.clone());
                }
            }
        }
        let cell = {
            let mut guard = self.inflight.lock().unwrap();
            match &*guard {
                Some(cell) => cell.clone(),
                None => {
                    let cell = Arc::new(tokio::sync::OnceCell::new());
                    *guard = Some(cell.clone());
                    cell
                }
            }
        };
        if let Some(existing) = cell.get() {
            return existing.clone();
        }
        let result = lease
            .request_lease(data_dir, AUTH_LEASE_MAX_MIN_VALIDITY_MS)
            .await;
        if let Ok(token) = &result {
            *self.cached.lock().unwrap() = Some(token.clone());
        }
        {
            let mut guard = self.inflight.lock().unwrap();
            *guard = None;
        }
        let _ = cell.set(result.clone());
        result
    }

    pub fn invalidate(&self, _reason: &str) {
        *self.cached.lock().unwrap() = None;
    }
}

struct DefaultLeaseFn;

impl LeaseFn for DefaultLeaseFn {
    fn request_lease(&self, data_dir: &Path, min_validity_ms: u64) -> LeaseFuture {
        let data_dir = data_dir.to_path_buf();
        Box::pin(async move { request_lease(&data_dir, Some(min_validity_ms)).await })
    }
}

fn managers() -> &'static Mutex<HashMap<PathBuf, Arc<TokenManager>>> {
    static MANAGERS: OnceLock<Mutex<HashMap<PathBuf, Arc<TokenManager>>>> = OnceLock::new();
    MANAGERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `getLeaseManager(dataDir, log)` asal.
pub fn get_lease_manager(data_dir: &Path) -> Arc<TokenManager> {
    let mut guard = managers().lock().unwrap();
    guard
        .entry(data_dir.to_path_buf())
        .or_insert_with(|| Arc::new(TokenManager::new()))
        .clone()
}

/// Cached-lease token for a connection's desktop install.
pub async fn get_lease_token(credentials: Option<&Value>) -> Result<LeasedToken, AuthLeaseError> {
    let data_dir = resolve_mcode_data_dir(credentials);
    let manager = get_lease_manager(&data_dir);
    manager.get_token(&data_dir, &DefaultLeaseFn).await
}

pub fn invalidate_lease_token(credentials: Option<&Value>, reason: &str) {
    let data_dir = resolve_mcode_data_dir(credentials);
    get_lease_manager(&data_dir).invalidate(reason);
}

pub fn module_name() -> &'static str {
    "open-sse/services/minimaxCodeLease.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_codec_and_endpoints() {
        let frame = encode_frame(&json!({"a": 1})).unwrap();
        assert_eq!(u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]), 7);
        let mut decoder = FrameDecoder::new();
        let frames = decoder.push(&frame).unwrap();
        assert_eq!(frames, vec![json!({"a": 1})]);
        // Split across pushes.
        let mut decoder2 = FrameDecoder::new();
        assert!(decoder2.push(&frame[..3]).unwrap().is_empty());
        assert_eq!(decoder2.push(&frame[3..]).unwrap().len(), 1);
        // Invalid length.
        let mut bad = FrameDecoder::new();
        assert!(bad.push(&[0, 0, 0, 0]).is_err());

        let ep = resolve_lease_endpoint(Path::new("/home/u/.minimax"), "linux").unwrap();
        assert_eq!(ep.transport, "unix");
        assert!(ep.endpoint.ends_with("mcode-auth-lease-v1.sock"));
        assert!(ep.capability_file.ends_with("mcode-auth-lease-v1.cap"));
        assert!(resolve_lease_endpoint(Path::new("relative"), "linux").is_err());

        let win = resolve_lease_endpoint(Path::new(r"C:\Users\u\.minimax"), "win32").unwrap();
        assert_eq!(win.transport, "pipe");
        assert!(win.endpoint.starts_with(WINDOWS_PIPE_PREFIX));
        assert_eq!(win.endpoint.len(), WINDOWS_PIPE_PREFIX.len() + 16);

        assert!(is_valid_capability(&"a".repeat(43)));
        assert!(!is_valid_capability(&"a".repeat(42)));
        assert!(!is_valid_capability(&"!".repeat(43)));
        assert!(is_lease_connection(Some(&json!({"authType": "mcode-lease"}))));
        assert!(!is_lease_connection(Some(&json!({"authType": "oauth"}))));
        assert_eq!(AuthLeaseError::new("WHATEVER", None).message, "auth lease failed");
        assert_eq!(
            AuthLeaseError::new("INVALID_REQUEST", None).message,
            "Desktop authentication request is invalid."
        );
    }

    #[tokio::test]
    async fn token_manager_caches_and_invalidates() {
        struct FakeLease;
        impl LeaseFn for FakeLease {
            fn request_lease(&self, _data_dir: &Path, _min_validity_ms: u64) -> LeaseFuture {
                Box::pin(async {
                    Ok(LeasedToken {
                        access_token: "tok".to_string(),
                        expires_at_ms: now_ms() as i64 + 10 * 60 * 1000,
                        generation: 3,
                    })
                })
            }
        }
        let manager = TokenManager::new();
        let first = manager.get_token(Path::new("/tmp"), &FakeLease).await.unwrap();
        let second = manager.get_token(Path::new("/tmp"), &FakeLease).await.unwrap();
        assert_eq!(first, second);
        manager.invalidate("test");
        let third = manager.get_token(Path::new("/tmp"), &FakeLease).await.unwrap();
        assert_eq!(third.access_token, "tok");
    }
}
