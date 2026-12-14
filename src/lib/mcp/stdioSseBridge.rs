//! Port 1:1 dari 9router `src/lib/mcp/stdioSseBridge.js` (183 baris, CommonJS).
//!
//! Mapping nama: `getOrSpawn -> get_or_spawn`, `registerSession ->
//! register_session`, `unregisterSession -> unregister_session`,
//! `sendToChild -> send_to_child`, `isRunning -> is_running`,
//! `findPlugin -> find_plugin`, `killAllBridges -> kill_all_bridges`.
//! Privat asal: `smartFilterText -> smart_filter_text`,
//! `collapseRepeated -> collapse_repeated`, `findNthSiblingEnd ->
//! find_nth_sibling_end`, `findLastNSiblingStart ->
//! find_last_n_sibling_start`, `filterFrame -> filter_frame`,
//! `getStore -> get_store`.
//!
//! ponytail SEAM: `LOCAL_STDIO_PLUGINS` asal
//! (`src/shared/constants/coworkPlugins.js`, 5-baris stub belum terport)
//! ditranskripsikan verbatim di bawah (satu-satunya entri: browsermcp,
//! `npx -y @browsermcp/mcp@latest`). Spawn memakai `tokio::process::Command`;
//! sesi SSE = callback `Fn(String)` (pemanggil membungkus Response stream).
//! Stdout anak dibaca sebagai baris newline-delimited JSON-RPC persis asal;
//! stderr diteruskan ke log `[mcp:<name>]` persis asal. Store global
//! (`__9routerMcpBridges`) -> OnceLock<Mutex<HashMap<...>>> proses.
//! Upgrade path: sumber plugin berpindah ke modul coworkPlugins saat
//! terdaftar (perilaku identik).

#![allow(dead_code)]

use std::collections::HashMap;
use tokio::io::{AsyncBufReadExt, BufReader};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;
use tokio::io::AsyncWriteExt as TokioAsyncWriteExt;
use tokio::process::{Child, Command};

const MAX_TEXT_CHARS: usize = 50000;
const COLLAPSE_THRESHOLD: usize = 30;
const COLLAPSE_KEEP_HEAD: usize = 10;
const COLLAPSE_KEEP_TAIL: usize = 5;

#[derive(Debug, Clone)]
pub struct LocalStdioPlugin {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub tool_names: Vec<String>,
}

/// Transkripsi `LOCAL_STDIO_PLUGINS` dari coworkPlugins.js asal (lihat header).
pub fn local_stdio_plugins() -> Vec<LocalStdioPlugin> {
    vec![LocalStdioPlugin {
        name: "browsermcp".to_string(),
        command: "npx".to_string(),
        args: vec!["-y".to_string(), "@browsermcp/mcp@latest".to_string()],
        tool_names: vec![
            "browser_navigate".to_string(),
            "browser_snapshot".to_string(),
            "browser_click".to_string(),
            "browser_type".to_string(),
            "browser_screenshot".to_string(),
            "browser_get_console_logs".to_string(),
            "browser_wait".to_string(),
            "browser_press_key".to_string(),
            "browser_go_back".to_string(),
            "browser_go_forward".to_string(),
        ],
    }]
}

// Drop noise nodes, collapse repeated siblings, hard-truncate. Preserve [ref=eXX].
pub fn smart_filter_text(text: &str) -> String {
    if text.len() < 2000 {
        return text.to_string();
    }
    let mut out = strip_generic_lines(text);
    out = collapse_repeated(&out);
    if out.len() > MAX_TEXT_CHARS {
        let head_len = MAX_TEXT_CHARS - 300;
        let head = slice_chars(&out, head_len);
        out = format!(
            "{head}\n\n... [truncated {} chars by 9router bridge. Page is large; ask user to scroll/navigate to a specific section, or click an element with the refs shown above]",
            text.len() - head.len()
        );
    }
    out
}

fn slice_chars(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// `out.replace(/^\s*-\s*generic:?\s*$/gm, "")` + `...text:\s*""...`.
fn strip_generic_lines(text: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let t = line.trim();
        if is_noise_line(t) {
            continue;
        }
        out_lines.push(line.to_string());
    }
    out_lines.join("\n")
}

fn is_noise_line(trimmed: &str) -> bool {
    // /^\s*-\s*generic:?\s*$/  pada baris yang sudah di-trim.
    let Some(rest) = trimmed.strip_prefix('-') else { return false };
    let rest = rest.trim_start();
    if rest == "generic" || rest == "generic:" {
        return true;
    }
    // /^\s*-\s*text:\s*""\s*$/
    if let Some(r2) = rest.strip_prefix("text:") {
        let r2 = r2.trim();
        if r2 == "\"\"" {
            return true;
        }
    }
    false
}

fn parse_sibling_prefix(line: &str) -> Option<(String, String)> {
    // /^(\s*)-\s*([a-zA-Z]+)\b/
    let mut i = 0usize;
    let bytes = line.as_bytes();
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'-' {
        return None;
    }
    let indent = line[..i].to_string();
    i += 1;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == start {
        return None;
    }
    // \b: karakter berikutnya bukan word char (atau akhir string).
    if i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphanumeric() || c == b'_' {
            return None;
        }
    }
    Some((indent, line[start..i].to_string()))
}

// Group consecutive lines sharing the same leading indent + role prefix; collapse if >= COLLAPSE_THRESHOLD.
pub fn collapse_repeated(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let Some((indent, role)) = parse_sibling_prefix(line) else {
            out.push(line.to_string());
            i += 1;
            continue;
        };
        let mut j = i;
        while j < lines.len() {
            let ln = lines[j];
            if let Some((ind2, role2)) = parse_sibling_prefix(ln) {
                if ind2 == indent && role2 == role {
                    j += 1;
                    continue;
                }
            }
            if ln.starts_with(&format!("{indent} ")) || ln.starts_with(&format!("{indent}\t")) {
                j += 1;
                continue;
            }
            break;
        }
        let group_len = j - i;
        if group_len >= COLLAPSE_THRESHOLD {
            let head_end = find_nth_sibling_end(&lines, i, &indent, &role, COLLAPSE_KEEP_HEAD);
            let tail_start = find_last_n_sibling_start(&lines, j, &indent, &role, COLLAPSE_KEEP_TAIL);
            for k in i..head_end {
                out.push(lines[k].to_string());
            }
            out.push(format!(
                "{indent}... [{} similar \"{role}\" items omitted by 9router bridge]",
                group_len - COLLAPSE_KEEP_HEAD - COLLAPSE_KEEP_TAIL
            ));
            for k in tail_start.min(j)..j {
                out.push(lines[k].to_string());
            }
        } else {
            for k in i..j {
                out.push(lines[k].to_string());
            }
        }
        i = j;
    }
    out.join("\n")
}

fn find_nth_sibling_end(lines: &[&str], start: usize, indent: &str, role: &str, n: usize) -> usize {
    let mut count = 0usize;
    for k in start..lines.len() {
        if let Some((ind, r)) = parse_sibling_prefix(lines[k]) {
            if ind == indent && r == role {
                count += 1;
                if count > n {
                    return k;
                }
            }
        }
    }
    lines.len()
}

fn find_last_n_sibling_start(lines: &[&str], end: usize, indent: &str, role: &str, n: usize) -> usize {
    let mut positions: Vec<usize> = Vec::new();
    for k in 0..end {
        if let Some((ind, r)) = parse_sibling_prefix(lines[k]) {
            if ind == indent && r == role {
                positions.push(k);
            }
        }
    }
    if positions.len() > n {
        positions[positions.len() - n]
    } else {
        end
    }
}

// Apply filter to JSON-RPC tool/result content text blocks only.
pub fn filter_frame(line: &str) -> String {
    let mut msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return line.to_string(),
    };
    let mut mutated = false;
    if let Some(content) = msg.pointer_mut("/result/content") {
        if let Value::Array(items) = content {
            for item in items {
                if item.get("type").and_then(Value::as_str) == Some("text") {
                    if let Some(text) = item.get("text").and_then(Value::as_str).map(|s| s.to_string()) {
                        let filtered = smart_filter_text(&text);
                        if filtered != text {
                            if let Value::Object(m) = item {
                                m.insert("text".to_string(), Value::String(filtered));
                            }
                            mutated = true;
                        }
                    }
                }
            }
        }
    }
    if mutated {
        serde_json::to_string(&msg).unwrap_or_else(|_| line.to_string())
    } else {
        line.to_string()
    }
}

pub type SessionSender = Arc<dyn Fn(&str) + Send + Sync>;

pub struct BridgeEntry {
    pub child: Child,
    pub sessions: HashMap<String, SessionSender>,
    pub stdin: tokio::process::ChildStdin,
}

fn store() -> &'static Mutex<HashMap<String, Arc<Mutex<BridgeEntry>>>> {
    static S: OnceLock<Mutex<HashMap<String, Arc<Mutex<BridgeEntry>>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_store() -> &'static Mutex<HashMap<String, Arc<Mutex<BridgeEntry>>>> {
    store()
}

// Only preset stdio plugins may spawn. No user-defined commands (RCE prevention).
pub fn find_plugin(name: &str) -> Option<LocalStdioPlugin> {
    local_stdio_plugins().into_iter().find(|p| p.name == name)
}

fn child_running(child: &mut Child) -> bool {
    // JS: `!entry.proc.killed && entry.proc.exitCode === null`
    // try_wait Ok(None) = masih jalan.
    matches!(child.try_wait(), Ok(None))
}

/// `getOrSpawn(name)` — spawn bila belum ada / sudah mati.
pub async fn get_or_spawn(name: &str) -> Result<Arc<Mutex<BridgeEntry>>, String> {
    {
        let guard = get_store().lock().unwrap();
        if let Some(entry) = guard.get(name) {
            let running = {
                let mut e = entry.lock().unwrap();
                child_running(&mut e.child)
            };
            if running {
                return Ok(entry.clone());
            }
        }
    }

    let plugin = match find_plugin(name) {
        Some(p) => p,
        None => return Err(format!("Unknown local plugin: {name}")),
    };

    let mut cmd = Command::new(&plugin.command);
    cmd.args(&plugin.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Err(e.to_string()),
    };
    let stdin = child.stdin.take().ok_or_else(|| format!("Bridge stdin unavailable: {name}"))?;
    let stdout = child.stdout.take().ok_or_else(|| format!("Bridge stdout unavailable: {name}"))?;
    let stderr = child.stderr.take();

    let entry = Arc::new(Mutex::new(BridgeEntry {
        child,
        sessions: HashMap::new(),
        stdin,
    }));

    // Parse newline-delimited JSON-RPC from child stdout, broadcast to all sessions.
    {
        let entry_clone = entry.clone();
        let name_clone = name.to_string();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let raw = line.trim();
                        if raw.is_empty() {
                            continue;
                        }
                        let filtered = filter_frame(raw);
                        let frame = format!("event: message\ndata: {filtered}\n\n");
                        let sessions: Vec<SessionSender> = {
                            let e = entry_clone.lock().unwrap();
                            e.sessions.values().cloned().collect()
                        };
                        for send in &sessions {
                            send(&frame);
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = name_clone;
            // proc.on("exit"): hapus dari store.
            get_store().lock().unwrap().remove(&name_clone);
        });
    }

    if let Some(stderr) = stderr {
        let name_clone = name.to_string();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let text = line.trim();
                        if !text.is_empty() {
                            println!("[mcp:{name_clone}] {text}");
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    get_store().lock().unwrap().insert(name.to_string(), entry.clone());
    Ok(entry)
}

/// `registerSession(name, sendFn)` -> session id (uuid).
pub async fn register_session<F>(name: &str, send_fn: F) -> Result<String, String>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let entry = get_or_spawn(name).await?;
    let sid = uuid::Uuid::new_v4().to_string();
    entry.lock().unwrap().sessions.insert(sid.clone(), Arc::new(send_fn));
    Ok(sid)
}

/// `unregisterSession(name, sid)` — tanpa sesi tersisa, child dimatikan.
pub async fn unregister_session(name: &str, sid: &str) {
    let entry = {
        let guard = get_store().lock().unwrap();
        guard.get(name).cloned()
    };
    if let Some(entry) = entry {
        let should_kill = {
            let mut e = entry.lock().unwrap();
            e.sessions.remove(sid);
            e.sessions.is_empty()
        };
        if should_kill {
            let mut e = entry.lock().unwrap();
            let _ = e.child.kill().await;
            get_store().lock().unwrap().remove(name);
        }
    }
}

// Kill all spawned MCP children — called on app shutdown to prevent orphans.
pub async fn kill_all_bridges() {
    let entries: Vec<Arc<Mutex<BridgeEntry>>> = {
        let mut guard = get_store().lock().unwrap();
        let taken: Vec<_> = guard.drain().map(|(_, v)| v).collect();
        taken
    };
    for entry in entries {
        let mut e = entry.lock().unwrap();
        let _ = e.child.kill().await;
    }
}

/// `sendToChild(name, jsonRpc)`.
pub async fn send_to_child(name: &str, json_rpc: &Value) -> Result<(), String> {
    let entry = {
        let guard = get_store().lock().unwrap();
        guard.get(name).cloned()
    };
    let Some(entry) = entry else {
        return Err(format!("Bridge not running: {name}"));
    };
    let line = format!("{}\n", serde_json::to_string(json_rpc).unwrap_or_default());
    let mut e = entry.lock().unwrap();
    e.stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|_| format!("Bridge not running: {name}"))
}

/// `isRunning(name)`.
pub fn is_running(name: &str) -> bool {
    let guard = get_store().lock().unwrap();
    match guard.get(name) {
        Some(entry) => {
            let mut e = entry.lock().unwrap();
            child_running(&mut e.child)
        }
        None => false,
    }
}

pub fn module_name() -> &'static str {
    "src/lib/mcp/stdioSseBridge.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_frame_only_text_blocks() {
        let line = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"hello"}]}}"#;
        assert_eq!(filter_frame(line), line);
        let bad = "bukan json";
        assert_eq!(filter_frame(bad), bad);
    }

    #[test]
    fn smart_filter_short_passthrough() {
        let short = "pendek";
        assert_eq!(smart_filter_text(short), short);
    }

    #[test]
    fn collapse_repeated_siblings() {
        let mut text = String::from("- generic\n");
        // 40 sibling "link" + 1 noise generic
        for i in 0..40 {
            text.push_str(&format!("- link \"item{i}\" [ref=e{i}]\n"));
        }
        let out = collapse_repeated(&text);
        assert!(out.contains("similar \"link\" items omitted by 9router bridge"));
        assert!(out.contains("[ref=e0]"));
        assert!(out.contains("[ref=e39]"));
    }

    #[test]
    fn unknown_plugin_rejected() {
        assert!(find_plugin("browsermcp").is_some());
        assert!(find_plugin("rm -rf /").is_none());
        assert!(!is_running("tidak-ada"));
    }
}
