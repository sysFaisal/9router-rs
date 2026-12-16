//! Port 1:1 dari 9router `open-sse/executors/devin-cli.js` (847 baris).
//!
//! `DevinCliExecutor extends BaseExecutor("devin-cli", { id: "devin-cli",
//! baseUrl: "devin://acp/stdio" })`:
//! - `buildUrl()` -> `"devin://acp/stdio"`, `buildHeaders()` -> `{}`,
//!   `transformRequest()` -> `null` (body tidak diubah; prompt dibangun dari
//!   body di `execute`).
//! - `execute`: spawn `devin acp` (stdio di-pipe), bicara ACP JSON-RPC 2.0:
//!   `initialize` -> `session/new` (model + cwd + mcpServers) ->
//!   `session/prompt`, lalu stream notifikasi `session/update` sebagai chunk
//!   SSE OpenAI. Client tools (`body.tools`) diekspos sebagai MCP server stdio
//!   `clientTools`; panggilan devin ke sana di-bridge menjadi OpenAI
//!   `tool_calls` dan turn diakhiri dengan `finish_reason: "tool_calls"`.
//! - Auth: noAuth — subprocess mewarisi env parent (kredensial tersimpan hasil
//!   `devin auth login`). `WINDSURF_API_KEY` TIDAK PERNAH diinjeksikan dari
//!   credentials (key bocor menimpa stored creds -> `-32000 invalid api key`);
//!   di port ini env tersebut bahkan dihapus dari env subprocess.
//! - Binary discovery: `CLI_DEVIN_BIN` -> path installer platform -> PATH.
//!   Binary node untuk MCP `clientTools`: env `CLI_DEVIN_NODE_BIN` -> PATH ->
//!   literal `"node"` (lihat `resolve_node_binary`).
//!
//! Perbedaan yang dipaksa bahasa (ponytail, upgrade path dinyatakan):
//! - Node `child_process.spawn` -> `tokio::process::Command`. Stream keluar
//!   dibangun lewat channel `tokio::sync::mpsc` + `futures_util::stream::unfold`
//!   dibungkus `axum::body::Body::from_stream` ke [`reqwest::Response::from`],
//!   menggantikan `ReadableStream` + `new Response(...)` asal.
//! - `ExecutorRequest` Rust tidak membawa `log` (JS
//!   `execute({ ..., signal, log })`); `signal` dipetakan dari `req.abort`
//!   (`Option<CancellationToken>` clone, pola `gemini-cli.rs`): token
//!   di-thread ke `execute_always_streaming` -> `run_devin_child`, dipoll di
//!   kepala loop baca stdout dan di-race (`tokio::select!` biased) terhadap
//!   timeout recv 200ms. Cancelled -> stop loop, `child.kill().await` +
//!   `child.wait().await`, stream berakhir dengan error konstan values-free
//!   `"Request aborted"` (SECURITY: tanpa isi output child/token/path di
//!   pesan). `None` = perilaku lama persis (tanpa poll; `kill_on_drop`
//!   tetap). Disconnect client via receiver tertutup tetap jalur
//!   `Disconnected` terpisah. ponytail: `kill()` tokio di Unix = SIGKILL
//!   paksa, bukan SIGTERM POSIX eksplisit + grace ala JS asal — lebih kuat,
//!   tanpa hook cleanup child; bila sinyal bertahap dibutuhkan, kirim
//!   SIGTERM via crate signal (`nix`/`libc`) lalu grace sebelum kill.
//! - Regex `<cwd>...</cwd>` asal diganti scan manual bebas-regex
//!   ([`scan_cwd_tags`]); semantik sama untuk tag yang valid.
//! - Panjang string untuk estimasi token memakai unit UTF-16
//!   (`encode_utf16().count()`), meniru `String.length` JS persis.
//! - Windows `shell: true` asal (resolusi shell untuk `devin.exe`) diganti
//!   wrap `cmd /C <bin> <args...>` di cfg(windows).
//! - `execute_json` mendelegasikan ke jalur streaming: JS asal selalu
//!   men-stream (tidak ada jalur non-stream di `execute`); konversi SSE->JSON
//!   untuk client non-stream terjadi di hilir (`chatCore` Rust), sama seperti
//!   `streamToJsonConverter` di hilir jalur JS.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value as JsonValue};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::mpsc;

use crate::open_sse_executors::base::{BaseExecutor, Headers};
use crate::open_sse_executors::open_sse_utils_sse::{chat_chunk_sse, sse_chunk};

// ─── Binary discovery ────────────────────────────────────────────────────────

/// `resolveDevinBin()` JS — port 1:1.
fn resolve_devin_bin() -> String {
    // 1. Explicit override
    if let Ok(env_bin) = std::env::var("CLI_DEVIN_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    let is_win = cfg!(windows);
    let home = std::env::home_dir().unwrap_or_default();

    // 2. Known installer / package-manager locations. spawn uses shell:false on
    //    macOS/Linux, so PATH alone may miss ~/.local/bin, Homebrew, Scoop,
    //    etc. when the server runs detached (tray/daemon/launchd) without a
    //    login shell — probe these explicitly before falling back to PATH.
    let candidates: Vec<PathBuf> = if is_win {
        let local_app_data = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        vec![
            // Official installer: %LOCALAPPDATA%\devin\cli\bin\devin.exe
            local_app_data.join("devin").join("cli").join("bin").join("devin.exe"),
            home.join(".local").join("bin").join("devin.exe"),
            home.join("scoop").join("shims").join("devin.exe"),
            local_app_data.join("Programs").join("devin").join("devin.exe"),
        ]
    } else {
        vec![
            home.join(".local").join("share").join("devin").join("bin").join("devin"),
            home.join(".devin").join("bin").join("devin"),
            home.join(".local").join("bin").join("devin"), // pipx / user install
            PathBuf::from("/opt/homebrew/bin/devin"),       // Homebrew (Apple Silicon)
            PathBuf::from("/usr/local/bin/devin"),          // Homebrew (Intel) / manual
            PathBuf::from("/usr/bin/devin"),
        ]
    };
    for candidate in &candidates {
        if candidate.exists() {
            return candidate.to_string_lossy().into_owned();
        }
    }

    // 3. Fallback — rely on process.env.PATH
    if is_win { "devin.exe".to_string() } else { "devin".to_string() }
}

/// Resolusi binary node untuk `clientTools.command` (padanan
/// `process.execPath` JS: binary node yang menjalankan server). Binary Rust
/// tidak punya node, dan `current_exe()` adalah binary server ini — BUKAN
/// node — sehingga tidak dipakai. Urutan: env `CLI_DEVIN_NODE_BIN` (bila
/// menunjuk file yang ada, atau nama bare yang ter-resolve di PATH) > `node`
/// di PATH > literal `"node"` (spawn oleh devin gagal jujur bila absen).
/// SECURITY: override env adalah jalur operator lokal, sama kelasnya dengan
/// `CLI_DEVIN_BIN`; nilai env tidak pernah di-log di sini.
fn resolve_node_binary() -> String {
    // Windows: `<base>.exe` lalu ekstensi PATHEXT, terakhir nama polos;
    // nama ber-ekstensi dipakai apa adanya. Non-Windows: nama polos saja.
    let expand = |base: &str| -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        if cfg!(windows) && Path::new(base).extension().is_none() {
            names.push(format!("{base}.exe"));
            if let Ok(pathext) = std::env::var("PATHEXT") {
                for ext in pathext.split(';') {
                    let ext = ext.trim();
                    if ext.is_empty() {
                        continue;
                    }
                    let name = if ext.starts_with('.') {
                        format!("{base}{ext}")
                    } else {
                        format!("{base}.{ext}")
                    };
                    if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                        names.push(name);
                    }
                }
            }
        }
        names.push(base.to_string());
        names
    };
    let path_lookup = |names: &[String]| -> Option<String> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
        None
    };

    // 1. Explicit override — hanya bila valid; nilai invalid diabaikan
    //    diam-diam (tanpa log) dan resolusi lanjut ke PATH.
    if let Ok(env_bin) = std::env::var("CLI_DEVIN_NODE_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            let path = Path::new(trimmed);
            if path.is_file() {
                return trimmed.to_string();
            }
            // Nama bare (tanpa separator direktori) boleh ter-resolve via PATH.
            let is_bare = path
                .parent()
                .map(|p| p.as_os_str().is_empty())
                .unwrap_or(true);
            if is_bare {
                if let Some(found) = path_lookup(&expand(trimmed)) {
                    return found;
                }
            }
        }
    }

    // 2. `node` di PATH proses server.
    if let Some(found) = path_lookup(&expand("node")) {
        return found;
    }

    // 3. Fallback literal — biarkan spawn gagal dengan error aslinya.
    "node".to_string()
}

// ─── ACP JSON-RPC helper ─────────────────────────────────────────────────────

/// `rpc(method, params, id)` JS.
fn rpc(method: &str, params: &JsonValue, id: Option<i64>) -> String {
    let mut msg = Map::new();
    msg.insert("jsonrpc".to_string(), JsonValue::String("2.0".to_string()));
    msg.insert("method".to_string(), JsonValue::String(method.to_string()));
    msg.insert("params".to_string(), params.clone());
    if let Some(id) = id {
        msg.insert("id".to_string(), json!(id));
    }
    serde_json::to_string(&JsonValue::Object(msg)).unwrap_or_default() + "\n"
}

// ─── Client-tools → MCP bridge ───────────────────────────────────────────────
// devin only invokes built-in + MCP tools, not OpenAI function-calling schemas.
// body.tools are exposed as a stdio MCP server "clientTools" so devin can call
// them. When devin calls one, we emit OpenAI tool_use and end the turn; the
// client executes and returns tool_result on the next request. That next request
// re-spawns with the full history (including tool_calls + tool results) and
// seeds the MCP server with those results so a re-call gets the real data.
// Tool schemas via DEVIN_MCP_TOOLS; prior results via DEVIN_MCP_RESULTS.

/// `CLIENT_TOOLS_MCP_SCRIPT` JS (konten file `.mjs` persis, trimStart saja).
const CLIENT_TOOLS_MCP_SCRIPT: &str = r#"import readline from "node:readline";
const TOOLS = JSON.parse(process.env.DEVIN_MCP_TOOLS || "[]");
const RESULTS = JSON.parse(process.env.DEVIN_MCP_RESULTS || "{}");
const rl = readline.createInterface({ input: process.stdin });
function send(o){ process.stdout.write(JSON.stringify(o) + "\n"); }
rl.on("line", (line) => {
  let m; try { m = JSON.parse(line); } catch { return; }
  if (m.method === "initialize") {
    send({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2024-11-05", capabilities: { tools: {} }, serverInfo: { name: "clientTools", version: "1.0" } } });
  } else if (m.method === "tools/list") {
    send({ jsonrpc: "2.0", id: m.id, result: { tools: TOOLS } });
  } else if (m.method === "tools/call") {
    const name = m.params?.name || "";
    const seeded = RESULTS[name];
    const text = seeded !== undefined
      ? String(seeded)
      : "(awaiting client tool_result)";
    process.stderr.write("[client-tools] tool_call name=" + name + " seeded=" + (seeded !== undefined) + "\n");
    send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text }] } });
  }
});
"#;

/// `ensureClientToolsScript()` JS. Selalu rewrite agar upgrade script mendarat
/// tanpa restart proses.
fn ensure_client_tools_script() -> Result<PathBuf, String> {
    let script_path = std::env::temp_dir().join("9router-devin-client-tools.mjs");
    std::fs::write(&script_path, CLIENT_TOOLS_MCP_SCRIPT)
        .map_err(|e| format!("write client-tools MCP script failed: {e}"))?;
    Ok(script_path)
}

/// Prefix MCP asal (`MCP_TOOL_PREFIX`).
const MCP_TOOL_PREFIX: &str = "mcp_";

/// `toMcpToolName(name)` JS.
fn to_mcp_tool_name(name: &str) -> String {
    if name.starts_with(MCP_TOOL_PREFIX) {
        name.to_string()
    } else {
        format!("{MCP_TOOL_PREFIX}{name}")
    }
}

/// `fromMcpToolName(name)` JS.
fn from_mcp_tool_name(name: &str) -> String {
    name.strip_prefix(MCP_TOOL_PREFIX)
        .map(str::to_string)
        .unwrap_or_else(|| name.to_string())
}

/// Kebeneran JS (`Boolean(v)`): null/undefined/false/0/"" falsy; array/object
/// (termasuk kosong) truthy. Dipakai untuk rantai `||`/`??`-adjacent asal.
fn is_truthy(v: &JsonValue) -> bool {
    match v {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        JsonValue::String(s) => !s.is_empty(),
        JsonValue::Array(_) | JsonValue::Object(_) => true,
    }
}

/// `String(v)` JS untuk nilai JSON yang mungkin masuk template literal /
/// `String(...)` asal. `undefined` (key absen) -> `"undefined"`, `null` -> `"null"`.
fn js_tostring_opt(v: Option<&JsonValue>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(value) => js_tostring(value),
    }
}

fn js_tostring(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::String(s) => s.clone(),
        JsonValue::Array(arr) => arr
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_tostring(item) })
            .collect::<Vec<_>>()
            .join(","),
        JsonValue::Object(_) => "[object Object]".to_string(),
    }
}

/// `JSON.stringify(v)` JS (undefined -> undefined; di sini `""`).
fn js_json_stringify(v: &JsonValue) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// Rantai truthy `a || b || ...` atas nilai opsional: nilai pertama yang
/// truthy, atau None bila semua falsy/absen.
fn first_truthy<'a>(values: &[Option<&'a JsonValue>]) -> Option<&'a JsonValue> {
    values.iter().flatten().find(|v| is_truthy(v)).copied()
}

/// Panjang string dalam unit UTF-16 (`String.length` JS).
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `Math.ceil(n / 4)` JS untuk n >= 0.
fn ceil_div4(n: usize) -> usize {
    n.div_ceil(4)
}

// Map OpenAI tools ([{type:"function",function:{name,description,parameters}}])
// to MCP tool declarations ([{name,description,inputSchema}]).
// devin only discovers MCP tools whose name carries the `mcp_` prefix, so we
// add it here and strip it back when bridging the call to the client.
fn build_client_tools_mcp(
    tools: &[JsonValue],
    result_map: &Map<String, JsonValue>,
) -> Result<Option<JsonValue>, String> {
    let mut mcp_tools: Vec<JsonValue> = Vec::new();
    for t in tools {
        // JS: `if (!t) continue;`
        if !is_truthy(t) {
            continue;
        }
        // JS: `const f = t.function || t;` lalu `if (!f?.name) continue;`
        let f = t
            .get("function")
            .filter(|v| is_truthy(v))
            .unwrap_or(t);
        let name = match f.get("name").filter(|v| is_truthy(v)) {
            Some(v) => js_tostring(v),
            None => continue,
        };
        if name.is_empty() {
            continue;
        }
        // JS: `description: f.description || ""`
        let description = match f.get("description").filter(|v| is_truthy(v)) {
            Some(v) => js_tostring(v),
            None => String::new(),
        };
        // JS: `inputSchema: f.parameters || f.input_schema || {type:"object",properties:{}}`
        let input_schema = first_truthy(&[f.get("parameters"), f.get("input_schema")])
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        mcp_tools.push(json!({
            "name": to_mcp_tool_name(&name),
            "description": description,
            "inputSchema": input_schema,
        }));
    }
    if mcp_tools.is_empty() {
        return Ok(None);
    }
    let mut env = Map::new();
    env.insert(
        "DEVIN_MCP_TOOLS".to_string(),
        JsonValue::String(serde_json::to_string(&mcp_tools).unwrap_or_default()),
    );
    if !result_map.is_empty() {
        env.insert(
            "DEVIN_MCP_RESULTS".to_string(),
            JsonValue::String(serde_json::to_string(result_map).unwrap_or_default()),
        );
    }
    Ok(Some(json!({
        // JS: `process.execPath`. Resolusi env > PATH > "node" di
        // `resolve_node_binary`; `current_exe()` bukan node, tidak dipakai.
        "command": resolve_node_binary(),
        "args": [ensure_client_tools_script()?.to_string_lossy().into_owned()],
        "env": env,
    })))
}

// Extract tool_result content keyed by MCP tool name (mcp_<original>).
// Walks messages: assistant.tool_calls id→name, role=tool tool_call_id→content,
// ditambah blok Claude tool_use/tool_result.
fn extract_client_tool_results(messages: &[JsonValue]) -> Map<String, JsonValue> {
    let mut id_to_mcp_name: HashMap<String, String> = HashMap::new();
    let mut results = Map::new();
    for m in messages {
        let role = m.get("role").and_then(JsonValue::as_str).unwrap_or("");
        // OpenAI assistant.tool_calls
        if role == "assistant" {
            if let Some(tool_calls) = m.get("tool_calls").and_then(JsonValue::as_array) {
                for tc in tool_calls {
                    // JS: `tc?.function?.name || tc?.name`
                    let name = first_truthy(&[
                        tc.get("function").and_then(|f| f.get("name")),
                        tc.get("name"),
                    ]);
                    if let (Some(id), Some(name)) = (tc.get("id").filter(|v| is_truthy(v)), name) {
                        id_to_mcp_name.insert(js_tostring(id), to_mcp_tool_name(&js_tostring(name)));
                    }
                }
            }
            // Claude-style tool_use blocks in content
            if let Some(content) = m.get("content").and_then(JsonValue::as_array) {
                for b in content {
                    if b.get("type").and_then(JsonValue::as_str) == Some("tool_use") {
                        let id = b.get("id").filter(|v| is_truthy(v));
                        let name = b.get("name").filter(|v| is_truthy(v));
                        if let (Some(id), Some(name)) = (id, name) {
                            id_to_mcp_name.insert(js_tostring(id), to_mcp_tool_name(&js_tostring(name)));
                        }
                    }
                }
            }
        }
        // OpenAI role=tool
        if role == "tool" {
            if let Some(id) = m.get("tool_call_id").filter(|v| is_truthy(v)) {
                if let Some(mcp_name) = id_to_mcp_name.get(&js_tostring(id)).cloned() {
                    // JS: `typeof content === "string" ? content : JSON.stringify(content ?? "")`
                    let text = match m.get("content") {
                        Some(JsonValue::String(s)) => JsonValue::String(s.clone()),
                        other => JsonValue::String(js_json_stringify(
                            other.filter(|v| !v.is_null()).unwrap_or(&JsonValue::Null),
                        )),
                    };
                    results.insert(mcp_name, text);
                }
            }
        }
        // Claude-style tool_result blocks in user content
        if role == "user" {
            if let Some(content) = m.get("content").and_then(JsonValue::as_array) {
                for b in content {
                    if b.get("type").and_then(JsonValue::as_str) == Some("tool_result") {
                        if let Some(id) = b.get("tool_use_id").filter(|v| is_truthy(v)) {
                            if let Some(mcp_name) = id_to_mcp_name.get(&js_tostring(id)).cloned() {
                                let text = match b.get("content") {
                                    Some(JsonValue::String(s)) => JsonValue::String(s.clone()),
                                    other => JsonValue::String(js_json_stringify(
                                        other.filter(|v| !v.is_null()).unwrap_or(&JsonValue::Null),
                                    )),
                                };
                                results.insert(mcp_name, text);
                            }
                        }
                    }
                }
            }
        }
    }
    results
}

// Resolve workspace cwd from client request (Codex/CLI env context, body fields).
// Prefer an absolute existing path so agent file tools hit the user's project
// instead of os.tmpdir() (which made relative create/delete inconsistent).
fn resolve_workspace_cwd(body: &JsonValue) -> String {
    let mut candidates: Vec<String> = Vec::new();
    let mut push = |v: Option<&JsonValue>, candidates: &mut Vec<String>| {
        if let Some(s) = v.and_then(JsonValue::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                candidates.push(trimmed.to_string());
            }
        }
    };
    push(body.get("cwd"), &mut candidates);
    push(body.get("working_directory"), &mut candidates);
    push(body.get("workdir"), &mut candidates);
    push(body.get("workspace"), &mut candidates);
    push(body.get("metadata").and_then(|md| md.get("cwd")), &mut candidates);
    push(body.get("metadata").and_then(|md| md.get("working_directory")), &mut candidates);

    for msgs in [body.get("messages"), body.get("input")] {
        if let Some(arr) = msgs.and_then(JsonValue::as_array) {
            scan_messages_cwd(arr, &mut candidates);
        }
    }

    for c in &candidates {
        let p = Path::new(c);
        if p.is_absolute() {
            if let Ok(md) = std::fs::metadata(p) {
                if md.is_dir() {
                    return c.clone();
                }
            }
        }
    }
    std::env::temp_dir().to_string_lossy().into_owned()
}

/// `scanMessages` JS asal.
fn scan_messages_cwd(msgs: &[JsonValue], candidates: &mut Vec<String>) {
    for msg in msgs {
        if msg.is_null() {
            continue;
        }
        if let Some(s) = msg.as_str() {
            scan_cwd_tags(s, candidates);
            continue;
        }
        if let Some(content) = msg.get("content") {
            if let Some(s) = content.as_str() {
                scan_cwd_tags(s, candidates);
            } else if let Some(parts) = content.as_array() {
                for p in parts {
                    if let Some(s) = p.as_str() {
                        scan_cwd_tags(s, candidates);
                    } else if p.is_object() {
                        for key in ["text", "input_text", "content"] {
                            if let Some(s) = p.get(key).and_then(JsonValue::as_str) {
                                scan_cwd_tags(s, candidates);
                            }
                        }
                    }
                }
            }
        }
        // Responses API input items (`msg.type === "message"`)
        if msg.get("type").and_then(JsonValue::as_str) == Some("message") {
            if let Some(parts) = msg.get("content").and_then(JsonValue::as_array) {
                for p in parts {
                    // JS: `scanText(p?.text || p?.input_text)`
                    let text = first_truthy(&[p.get("text"), p.get("input_text")]);
                    if let Some(s) = text.and_then(JsonValue::as_str) {
                        scan_cwd_tags(s, candidates);
                    }
                }
            }
        }
    }
}

/// Scan `<cwd>\s*([^<]+?)\s*</cwd>` (case-insensitive) tanpa regex —
/// ponytail: regex-free scan; upgrade path: crate regex bila pola rumit.
/// Indeks byte aman karena pencarian tag memakai salinan ASCII-lowercase
/// (panjang byte identik) dan konten dipotong dari string asal.
fn scan_cwd_tags(text: &str, candidates: &mut Vec<String>) {
    let lower = text.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(open_rel) = lower[pos..].find("<cwd>") {
        let mut idx = pos + open_rel + "<cwd>".len();
        // \s* leading
        while idx < text.len() {
            let ch = text[idx..].chars().next().unwrap();
            if ch.is_whitespace() {
                idx += ch.len_utf8();
            } else {
                break;
            }
        }
        let start = idx;
        let Some(lt_rel) = text[start..].find('<') else { break };
        let lt = start + lt_rel;
        if lower[lt..].starts_with("</cwd>") {
            // \s* trailing asal: capture dipotong \s di ujung; ujung depan
            // sudah dilewati \s* di awal scan.
            let captured = text[start..lt].trim_end();
            if !captured.is_empty() {
                candidates.push(captured.to_string());
            }
            pos = lt + "</cwd>".len();
        } else {
            pos = lt + 1;
        }
    }
}

// ─── Multi-turn message → single prompt builder ─────────────────────────────

fn build_prompt_text(messages: &[JsonValue]) -> String {
    // Inline the whole conversation so the model has full context, including
    // prior tool_calls / tool_results so it can continue after a client round-trip.
    let mut lines: Vec<String> = Vec::new();
    for m in messages {
        if m.is_null() {
            // JS: m.role pada null melempar; pesan null tidak bertahan di
            // request nyata — perlakukan sebagai pesan user kosong.
            continue;
        }
        // JS: `String(m.role || "user")`
        let role = match m.get("role").filter(|v| is_truthy(v)) {
            Some(v) => js_tostring(v),
            None => "user".to_string(),
        };
        let mut text = String::new();
        match m.get("content") {
            Some(JsonValue::String(s)) => text = s.clone(),
            Some(JsonValue::Array(parts)) => {
                for p in parts {
                    if !p.is_object() {
                        continue;
                    }
                    match p.get("type").and_then(JsonValue::as_str) {
                        Some("text") => {
                            // JS: `String(p.text || "")`
                            if let Some(v) = p.get("text").filter(|v| is_truthy(v)) {
                                text.push_str(&js_tostring(v));
                            }
                        }
                        Some("tool_use") => {
                            // JS: input ?? {} lalu JSON.stringify
                            let input = p.get("input").filter(|v| !v.is_null());
                            let input_str = js_json_stringify(input.unwrap_or(&json!({})));
                            text.push_str(&format!(
                                "\n[Tool call {} id={}]\n{}\n",
                                js_tostring_opt(p.get("name")),
                                js_tostring_opt(p.get("id")),
                                input_str
                            ));
                        }
                        Some("tool_result") => {
                            let c = match p.get("content") {
                                Some(JsonValue::String(s)) => s.clone(),
                                other => js_json_stringify(
                                    other.filter(|v| !v.is_null()).unwrap_or(&JsonValue::Null),
                                ),
                            };
                            text.push_str(&format!(
                                "\n[Tool result id={}]\n{}\n",
                                js_tostring_opt(p.get("tool_use_id")),
                                c
                            ));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // OpenAI tool_calls on assistant messages
        if role == "assistant" {
            if let Some(tool_calls) = m.get("tool_calls").and_then(JsonValue::as_array) {
                if !tool_calls.is_empty() {
                    let mut segments: Vec<String> = Vec::new();
                    // JS: [text, ...parts].filter(Boolean).join("\n\n")
                    if !text.is_empty() {
                        segments.push(text.clone());
                    }
                    for tc in tool_calls {
                        // JS: `tc.function?.name || tc.name || "tool"`
                        let name = first_truthy(&[
                            tc.get("function").and_then(|f| f.get("name")),
                            tc.get("name"),
                        ])
                        .map(js_tostring)
                        .unwrap_or_else(|| "tool".to_string());
                        // JS: `tc.function?.arguments ?? tc.arguments ?? {}`
                        let args = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .filter(|v| !v.is_null())
                            .or_else(|| tc.get("arguments").filter(|v| !v.is_null()));
                        let arg_str = match args {
                            Some(JsonValue::String(s)) => s.clone(),
                            Some(v) => js_json_stringify(v),
                            None => js_json_stringify(&json!({})),
                        };
                        segments.push(format!(
                            "[Tool call {} id={}]\n{}",
                            name,
                            js_tostring_opt(tc.get("id")),
                            arg_str
                        ));
                    }
                    text = segments.join("\n\n");
                }
            }
        }
        // OpenAI role=tool messages
        if role == "tool" {
            let c = match m.get("content") {
                Some(JsonValue::String(s)) => s.clone(),
                other => js_json_stringify(
                    other.filter(|v| !v.is_null()).unwrap_or(&JsonValue::Null),
                ),
            };
            // JS: `m.tool_call_id || ""`
            let id = m.get("tool_call_id").filter(|v| is_truthy(v)).map(js_tostring).unwrap_or_default();
            text = format!("[Tool result id={id}]\n{c}");
        }
        if text.trim().is_empty() {
            continue;
        }
        if role == "system" {
            lines.push(format!("[System]\n{text}"));
        } else if role == "assistant" {
            lines.push(format!("[Assistant]\n{text}"));
        } else if role == "tool" {
            lines.push(format!("[Tool]\n{text}"));
        } else {
            lines.push(format!("[User]\n{text}"));
        }
    }
    if lines.is_empty() {
        "(empty)".to_string()
    } else {
        lines.join("\n\n")
    }
}

// ─── DevinCliExecutor ─────────────────────────────────────────────────────────

/// `DevinCliExecutor` (devin-cli.js) — `BaseExecutor("devin-cli", ...)`.
#[derive(Clone)]
pub struct DevinCliExecutor {
    pub base: BaseExecutor,
}

impl DevinCliExecutor {
    /// `constructor()`: `super("devin-cli", { id: "devin-cli", baseUrl: "devin://acp/stdio" })`.
    pub fn new() -> Self {
        DevinCliExecutor {
            base: BaseExecutor::new(
                "devin-cli",
                Some(json!({ "id": "devin-cli", "baseUrl": "devin://acp/stdio", "noAuth": true })),
            ),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl()` — port 1:1.
    pub fn build_url(&self) -> String {
        "devin://acp/stdio".to_string()
    }

    /// `buildHeaders()` — port 1:1 (`{}`).
    pub fn build_headers(&self) -> Headers {
        Headers::new()
    }

    /// `transformRequest()` — port 1:1: JS mengembalikan `null`.
    pub fn transform_request(&self) -> JsonValue {
        JsonValue::Null
    }

    /// `execute({ model, body, credentials, signal, log })` asal — selalu stream.
    /// ponytail: `signal` JS kini terhubung via `abort: Option<CancellationToken>`
    /// (clone `req.abort` dari trait; lihat header modul) — di-thread ke task
    /// pemilik child (`run_devin_child`) yang menghentikan child dengan
    /// kill+wait saat cancelled. `None` = tanpa polling (perilaku lama).
    /// SIGTERM POSIX eksplisit tetap di luar kontrak: `kill()` tokio = SIGKILL.
    async fn execute_always_streaming(
        &self,
        model: &str,
        body: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let b = body;
        let messages: Vec<JsonValue> = if let Some(arr) = b.get("messages").and_then(JsonValue::as_array) {
            arr.clone()
        } else if let Some(arr) = b.get("input").and_then(JsonValue::as_array) {
            arr.clone()
        } else {
            Vec::new()
        };
        let prompt_text = build_prompt_text(&messages);
        let workspace_cwd = resolve_workspace_cwd(b);
        let devin_bin = resolve_devin_bin();

        tracing::info!(
            target: "DEVIN",
            "devin acp → model={model}, bin={devin_bin}, cwd={workspace_cwd}"
        );

        // Optional MCP servers via DEVIN_MCP_SERVERS (JSON object, devin config format):
        //   {"echo":{"command":"/abs/node","args":["/srv/echo.js"],"env":{"K":"V"}}}
        // Plus body.tools (OpenAI schema) → exposed as a "clientTools" MCP
        // server so devin can invoke client-defined tools (bridged back below).
        // When any are present, a throwaway XDG_CONFIG_HOME holds devin/config.json so
        // the agent auto-connects them (session/new mcpServers alone doesn't spawn
        // them). Cleaned up on finish. NOTE: this replaces the user's global
        // devin MCP config for the subprocess.
        let mut mcp_servers = Map::new();
        if let Ok(mcp_json) = std::env::var("DEVIN_MCP_SERVERS") {
            let trimmed = mcp_json.trim();
            if !trimmed.is_empty() {
                match serde_json::from_str::<JsonValue>(trimmed) {
                    // JS: Object.assign(mcpServers, JSON.parse(mcpJson))
                    Ok(JsonValue::Object(obj)) => {
                        for (k, v) in obj {
                            mcp_servers.insert(k, v);
                        }
                    }
                    Ok(other) => {
                        // Object.assign dengan non-object: array menyalin
                        // indeks sebagai key; skalar tidak memberi key pakai.
                        if let Some(arr) = other.as_array() {
                            for (i, v) in arr.iter().enumerate() {
                                mcp_servers.insert(i.to_string(), v.clone());
                            }
                        }
                    }
                    Err(e) => {
                        tracing::info!(target: "DEVIN", "DEVIN_MCP_SERVERS parse failed: {e}");
                    }
                }
            }
        }
        let client_tools: Vec<JsonValue> = b
            .get("tools")
            .and_then(JsonValue::as_array)
            .map(|arr| arr.iter().filter(|t| is_truthy(t)).cloned().collect())
            .unwrap_or_default();
        let client_tool_results = extract_client_tool_results(&messages);
        let client_tools_mcp = build_client_tools_mcp(&client_tools, &client_tool_results)?;
        let has_client_tools = client_tools_mcp.is_some();
        if let Some(mcp) = client_tools_mcp {
            mcp_servers.insert("clientTools".to_string(), mcp);
            let seeded = client_tool_results.len();
            if seeded > 0 {
                tracing::info!(
                    target: "DEVIN",
                    "exposing {} client tool(s) as MCP (seeded {} result(s))",
                    client_tools.len(),
                    seeded
                );
            } else {
                tracing::info!(
                    target: "DEVIN",
                    "exposing {} client tool(s) as MCP",
                    client_tools.len()
                );
            }
        }

        let mut mcp_config_dir: Option<PathBuf> = None;
        if !mcp_servers.is_empty() {
            // JS: fs.mkdtempSync(path.join(os.tmpdir(), "devin-mcp-"))
            let dir = std::env::temp_dir().join(format!("devin-mcp-{}", uuid::Uuid::new_v4()));
            let dir_for_write = dir.clone();
            let write_result = (|| -> std::io::Result<PathBuf> {
                let cfg_dev = dir_for_write.join("devin");
                std::fs::create_dir_all(&cfg_dev)?;
                std::fs::write(
                    cfg_dev.join("config.json"),
                    serde_json::to_string(&json!({ "mcpServers": mcp_servers })).unwrap_or_default(),
                )?;
                Ok(dir_for_write)
            })();
            match write_result {
                Ok(path) => {
                    tracing::info!(target: "DEVIN", "mcp config written → {}", path.display());
                    mcp_config_dir = Some(path);
                }
                Err(e) => {
                    tracing::info!(target: "DEVIN", "mcp config write failed: {e}");
                    let _ = std::fs::remove_dir_all(&dir);
                    mcp_config_dir = None;
                }
            }
        }

        // Inherit the parent environment so devin resolves stored CLI credentials
        // (~/.local/share/devin/credentials.toml from `devin auth login`). Do NOT
        // inject WINDSURF_API_KEY: this provider is noAuth, and a bogus/leaked key
        // overrides stored creds and makes devin return -32000 "invalid api key".
        // Command inheriting env = `{ ...process.env }` asal; key tersebut
        // dihapus eksplisit agar tidak pernah sampai ke subprocess.
        // Auto-approve tool execution so the agent doesn't block waiting for a
        // session/request_permission response we never send (default mode would
        // hang the stream on the first shell/exec tool call). Override via env.
        // WARNING: bypass lets the agent run shell/modify FS unattended — local only.
        let permission_mode = std::env::var("DEVIN_PERMISSION_MODE")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "bypass".to_string());

        // Agent type: default (omitted) = full agent with built-in tools
        // (fs/shell/search). Override to `summarizer` (no tools, text-only) via
        // CLI_DEVIN_AGENT_TYPE for a safer, tool-less mode.
        let mut acp_args: Vec<String> = vec!["acp".to_string()];
        if let Ok(agent_type) = std::env::var("CLI_DEVIN_AGENT_TYPE") {
            let trimmed = agent_type.trim();
            if !trimmed.is_empty() {
                acp_args.push("--agent-type".to_string());
                acp_args.push(trimmed.to_string());
            }
        }

        // Spawn in the client workspace cwd so built-in file tools create/delete
        // relative paths in the user's project. MCP config still comes from
        // XDG_CONFIG_HOME (throwaway), not project .devin/.
        let mut command = if cfg!(windows) {
            // JS asal: `shell: process.platform === "win32"` (resolusi shell
            // untuk devin.exe). Padanan: `cmd /C`.
            let mut c = tokio::process::Command::new("cmd");
            c.arg("/C").arg(&devin_bin);
            for a in &acp_args {
                c.arg(a);
            }
            c
        } else {
            let mut c = tokio::process::Command::new(&devin_bin);
            c.args(&acp_args);
            c
        };
        command
            .env("DEVIN_PERMISSION_MODE", &permission_mode)
            .env_remove("WINDSURF_API_KEY")
            .current_dir(&workspace_cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        if let Some(dir) = &mcp_config_dir {
            command.env("XDG_CONFIG_HOME", dir);
        }

        let child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                // `child.on("error")` asal: ENOENT -> instruksi install;
                // error lain -> pesan spawn mentah. Keduanya code spawn_failed.
                let msg = if e.kind() == std::io::ErrorKind::NotFound
                    || e.to_string().contains("ENOENT")
                    || e.to_string().contains("not found")
                {
                    format!(
                        "Devin CLI not found: {devin_bin}. Install via https://cli.devin.ai or set CLI_DEVIN_BIN env var."
                    )
                } else {
                    format!("Devin CLI spawn error: {e}")
                };
                cleanup_mcp_dir(&mut mcp_config_dir);
                let sse = format!(
                    "{}{}",
                    sse_chunk(&json!({
                        "error": { "message": msg, "type": "devin_cli_error", "code": "spawn_failed" }
                    })),
                    "data: [DONE]\n\n"
                );
                return Ok(sse_response(futures_util::stream::iter(vec![Ok::<
                    axum::body::Bytes,
                    std::io::Error,
                >(axum::body::Bytes::from(sse))])));
            }
        };

        // Poll pra-spawn task: token sudah cancelled -> jangan mulai child
        // task; child drop di sini (kill_on_drop) dan MCP dir dibersihkan.
        // SECURITY: pesan error konstan values-free.
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            cleanup_mcp_dir(&mut mcp_config_dir);
            return Err("Request aborted".to_string());
        }

        let (tx, rx) = mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(16);
        tokio::spawn(run_devin_child(
            child,
            DevinRunConfig {
                model: model.to_string(),
                prompt_text,
                workspace_cwd,
                has_client_tools,
                mcp_config_dir,
            },
            tx,
            abort,
        ));

        Ok(sse_response(futures_util::StreamExt::fuse(futures_util::stream::unfold(
            rx,
            |mut rx| async move {
                rx.recv().await.map(|item| (item, rx))
            },
        ))))
    }
}

/// `cleanupMcp()` JS.
fn cleanup_mcp_dir(dir: &mut Option<PathBuf>) {
    if let Some(d) = dir.take() {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Response SSE 200 + header persis JS (`Content-Type: text/event-stream`,
/// `Cache-Control: no-cache`, `Connection: keep-alive`).
fn sse_response<S>(stream: S) -> reqwest::Response
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send + 'static,
{
    let http_response = axum::http::Response::builder()
        .status(200)
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-cache")
        .header("Connection", "keep-alive")
        .body(reqwest::Body::wrap_stream(stream))
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

struct DevinRunConfig {
    model: String,
    prompt_text: String,
    workspace_cwd: String,
    has_client_tools: bool,
    mcp_config_dir: Option<PathBuf>,
}

enum LoopEnd {
    Finished,
    Eof,
    Disconnected,
    Aborted,
}

/// Task pemilik child: pembaca stdout NDJSON + state machine ACP + emitter SSE.
/// Menggantikan `ReadableStream.start(controller)` + handler event child asal.
/// `abort: None` = tanpa polling (perilaku lama persis); cancelled ->
/// `Err("Request aborted")` konstan values-free setelah kill+wait child.
async fn run_devin_child(
    mut child: Child,
    cfg: DevinRunConfig,
    tx: mpsc::Sender<Result<axum::body::Bytes, std::io::Error>>,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // `child.stderr.on("data")` asal: log debug, potong 200 char.
    if let Some(stderr) = stderr {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let truncated: String = line.chars().take(200).collect();
                tracing::debug!(target: "DEVIN", "stderr: {truncated}");
            }
        });
    }

    // Reader task: baris NDJSON lewat channel agar recv bisa di-timeout
    // (cek disconnect) tanpa membatalkan read yang sedang berjalan.
    let (line_tx, mut line_rx) = mpsc::channel::<String>(32);
    if let Some(stdout) = stdout {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if line_tx.send(line).await.is_err() {
                    break;
                }
            }
        });
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut proc = DevinProcessor {
        model: cfg.model,
        prompt_text: cfg.prompt_text,
        workspace_cwd: cfg.workspace_cwd,
        has_client_tools: cfg.has_client_tools,
        mcp_config_dir: cfg.mcp_config_dir,
        tx,
        stdin: stdin.take(),
        stdin_closed: false,
        id_counter: 1,
        session_id: None,
        init_done: false,
        session_created: false,
        prompt_sent: false,
        response_id: format!("chatcmpl-devin-{now_ms}"),
        created: (now_ms / 1000) as i64,
        role_emitted: false,
        total_text: String::new(),
        finished: false,
        tool_use_emitted: false,
        pending_client_tools: HashMap::new(),
        disconnected: false,
    };

    // ── Send initialize ───────────────────────────────────────────────────
    proc.send_rpc(
        "initialize",
        &json!({
            "protocolVersion": "0.3",
            "clientInfo": { "name": "9router", "version": "1.0" },
            "capabilities": {},
        }),
    )
    .await;

    enum LoopRecv {
        Line(Option<String>),
        Timeout,
        Aborted,
    }

    let mut end = LoopEnd::Eof;
    loop {
        if proc.finished {
            end = LoopEnd::Finished;
            break;
        }
        if proc.tx.is_closed() {
            proc.disconnected = true;
            end = LoopEnd::Disconnected;
            break;
        }
        // Poll kepala loop baca stdout: cancelled berhenti sebelum recv
        // berikutnya; race di select bawah menutup jeda tunggu 200ms.
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            end = LoopEnd::Aborted;
            break;
        }
        let ev = match &abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => LoopRecv::Aborted,
                res = tokio::time::timeout(Duration::from_millis(200), line_rx.recv()) => match res {
                    Ok(line) => LoopRecv::Line(line),
                    Err(_) => LoopRecv::Timeout,
                },
            },
            None => match tokio::time::timeout(Duration::from_millis(200), line_rx.recv()).await {
                Ok(line) => LoopRecv::Line(line),
                Err(_) => LoopRecv::Timeout,
            },
        };
        match ev {
            LoopRecv::Aborted => {
                end = LoopEnd::Aborted;
                break;
            }
            LoopRecv::Timeout => continue,
            LoopRecv::Line(Some(line)) => {
                // ── stdout reader (NDJSON) ──────────────────────────────────
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<JsonValue>(trimmed) else {
                    continue; // ignore non-JSON lines (banner text, etc.)
                };
                proc.process_message(&msg).await;
            }
            LoopRecv::Line(None) => {
                end = LoopEnd::Eof;
                break;
            }
        }
    }

    // `child.on("close", code)` asal + timer SIGKILL 2s di `finish` asal:
    // beri kesempatan keluar bersih setelah stdin ditutup, lalu SIGKILL.
    // Aborted sama dengan Disconnected: kill tokio (SIGKILL Unix, bukan
    // SIGTERM+grace JS) + wait segera.
    let exit_status = if matches!(end, LoopEnd::Disconnected | LoopEnd::Aborted) {
        let _ = child.kill().await;
        child.wait().await.ok()
    } else {
        match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
            Ok(status) => status.ok(),
            Err(_) => {
                let _ = child.kill().await;
                child.wait().await.ok()
            }
        }
    };

    if matches!(end, LoopEnd::Eof) && !proc.finished {
        let code = exit_status.as_ref().and_then(|s| s.code());
        if code != Some(0) && exit_status.is_some() {
            // JS: `code !== 0 && !spawnError` — spawnError selalu null di
            // jalur ini (spawn gagal ditangani sebelum task dibuat).
            let code_str = code.map(|c| c.to_string()).unwrap_or_else(|| "null".to_string());
            if proc.role_emitted {
                proc.finish(None, "stop").await;
            } else {
                proc.finish(Some(format!("Devin CLI exited with code {code_str}")), "stop").await;
            }
        } else {
            proc.finish(None, "stop").await;
        }
    }
    // `cleanupMcp()` pada close (finish sudah membersihkan; idempoten).
    proc.cleanup_mcp();

    if matches!(end, LoopEnd::Aborted) {
        // SECURITY: pesan konstan values-free — tanpa isi output child,
        // token, atau path. `send().await` terbatas timeout 100ms agar
        // item abort terminal tidak hilang diam-diam saat channel penuh
        // (try_send lama), tanpa deadlock bila consumer sudah pergi:
        // receiver mati membuat `send` langsung Err.
        let _ = tokio::time::timeout(
            Duration::from_millis(100),
            proc.tx.send(Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "Request aborted",
            ))),
        )
        .await;
        return Err("Request aborted".to_string());
    }
    Ok(())
}

/// State machine ACP asal (`sendRpc`/`emitDelta`/`emitToolUse`/`finish` +
/// pemrosesan satu baris stdout). Field mengikuti variabel closure JS.
struct DevinProcessor {
    model: String,
    prompt_text: String,
    workspace_cwd: String,
    has_client_tools: bool,
    mcp_config_dir: Option<PathBuf>,
    tx: mpsc::Sender<Result<axum::body::Bytes, std::io::Error>>,
    stdin: Option<ChildStdin>,
    stdin_closed: bool,
    id_counter: i64,
    session_id: Option<JsonValue>,
    init_done: bool,
    session_created: bool,
    prompt_sent: bool,
    response_id: String,
    created: i64,
    role_emitted: bool,
    total_text: String,
    finished: bool,
    tool_use_emitted: bool,
    /// ACP tool_call upsert-by-id (JS Map<toolCallId, originalName>).
    pending_client_tools: HashMap<String, String>,
    disconnected: bool,
}

impl DevinProcessor {
    fn cleanup_mcp(&mut self) {
        cleanup_mcp_dir(&mut self.mcp_config_dir);
    }

    /// `emit(data)` JS — false bila receiver/stream sudah mati.
    async fn emit(&mut self, data: String) -> bool {
        if self.finished {
            return false;
        }
        match self
            .tx
            .send(Ok(axum::body::Bytes::from(data)))
            .await
        {
            Ok(()) => true,
            Err(_) => {
                self.disconnected = true;
                false
            }
        }
    }

    /// `sendRpc(method, params)` JS; mengembalikan id bila terkirim.
    async fn send_rpc(&mut self, method: &str, params: &JsonValue) -> Option<i64> {
        if self.stdin_closed || self.stdin.is_none() {
            return None;
        }
        let id = self.id_counter;
        self.id_counter += 1;
        let line = rpc(method, params, Some(id));
        self.write_stdin_raw(line.as_bytes()).await;
        Some(id)
    }

    async fn write_stdin_raw(&mut self, bytes: &[u8]) {
        if let Some(stdin) = self.stdin.as_mut() {
            // JS: try/catch seputar write — error setelah close diabaikan.
            let _ = stdin.write_all(bytes).await;
            let _ = stdin.flush().await;
        }
    }

    fn close_stdin(&mut self) {
        if !self.stdin_closed {
            self.stdin_closed = true;
            // Drop menutup pipe (JS: child.stdin.end()).
            drop(self.stdin.take());
        }
    }

    /// `emitDelta(delta)` JS. `delta_json` adalah payload delta apa adanya
    /// (string dalam praktiknya); akumulasi total mengikuti koersi JS
    /// (`totalText += delta`).
    async fn emit_delta(&mut self, delta_json: &JsonValue) {
        if !self.role_emitted {
            self.emit(chat_chunk_sse(
                &json!(self.response_id),
                &json!(self.created),
                &json!(self.model),
                &json!({ "role": "assistant", "content": "" }),
                Some(&JsonValue::Null),
            ))
            .await;
            self.role_emitted = true;
        }
        self.total_text.push_str(&js_tostring(delta_json));
        self.emit(chat_chunk_sse(
            &json!(self.response_id),
            &json!(self.created),
            &json!(self.model),
            &json!({ "content": delta_json }),
            Some(&JsonValue::Null),
        ))
        .await;
    }

    /// `emitToolUse(toolName, args, toolCallId)` JS.
    async fn emit_tool_use(&mut self, tool_name: &str, args: &JsonValue, tool_call_id: &str) {
        // JS: `typeof args === "string" ? args : JSON.stringify(args ?? {})`
        let args_str = match args {
            JsonValue::String(s) => s.clone(),
            JsonValue::Null => js_json_stringify(&json!({})),
            other => js_json_stringify(other),
        };
        if !self.role_emitted {
            self.emit(chat_chunk_sse(
                &json!(self.response_id),
                &json!(self.created),
                &json!(self.model),
                &json!({ "role": "assistant", "content": null }),
                Some(&JsonValue::Null),
            ))
            .await;
            self.role_emitted = true;
        }
        self.emit(chat_chunk_sse(
            &json!(self.response_id),
            &json!(self.created),
            &json!(self.model),
            &json!({
                "tool_calls": [{
                    "index": 0,
                    "id": tool_call_id,
                    "type": "function",
                    "function": { "name": tool_name, "arguments": args_str },
                }],
            }),
            Some(&JsonValue::Null),
        ))
        .await;
    }

    /// `finish(error, finishReason = "stop")` JS.
    async fn finish(&mut self, error: Option<String>, finish_reason: &str) {
        if self.finished {
            return;
        }
        self.finished = true;

        if let Some(error) = error {
            self.emit_force(sse_chunk(&json!({
                "error": { "message": error, "type": "devin_cli_error" }
            })))
            .await;
        } else {
            let prompt_len = js_len(&self.prompt_text);
            let total_len = js_len(&self.total_text);
            let chunk = json!({
                "id": self.response_id,
                "object": "chat.completion.chunk",
                "created": self.created,
                "model": self.model,
                "choices": [{ "index": 0, "delta": {}, "finish_reason": finish_reason }],
                "usage": {
                    "prompt_tokens": ceil_div4(prompt_len),
                    "completion_tokens": ceil_div4(total_len),
                    "total_tokens": ceil_div4(prompt_len + total_len),
                    "estimated": true,
                },
            });
            self.emit_force(sse_chunk(&chunk)).await;
        }
        self.emit_force("data: [DONE]\n\n".to_string()).await;

        // Gracefully close stdin → devin will exit. Timer SIGKILL 2s asal
        // dieksekusi pemilik task setelah loop berhenti (lihat run_devin_child).
        self.close_stdin();
        self.cleanup_mcp();
    }

    /// Emit yang tetap jalan tepat sekali dari `finish` (flag `finished`
    /// sudah true sebelum emit terakhir asal; enqueue JS masih bekerja
    /// selama controller belum close).
    async fn emit_force(&mut self, data: String) {
        // Bypass guard `finished` di `emit`, tetapi hormati disconnect.
        if self.disconnected {
            return;
        }
        if self.tx.send(Ok(axum::body::Bytes::from(data))).await.is_err() {
            self.disconnected = true;
        }
    }

    /// Pemrosesan satu pesan stdout — urutan cabang persis handler `data` JS.
    async fn process_message(&mut self, msg: &JsonValue) {
        let has_result = msg.get("result").is_some();
        let has_method = msg.get("method").is_some();

        // ── Initialize response ───────────────────────────────────────────
        if !self.init_done && has_result && !has_method {
            self.init_done = true;
            // Create session with the client workspace cwd so agent file tools
            // resolve relative paths against the project (not /tmp).
            // `mcpServers` is required by devin 3000.2.x (must be a sequence);
            // omitting it returns -32602 "Invalid params: missing field mcpServers".
            // JS: `model: model || undefined` — key hilang bila model falsy.
            let mut params = Map::new();
            params.insert("cwd".to_string(), JsonValue::String(self.workspace_cwd.clone()));
            params.insert("mcpServers".to_string(), json!([]));
            if !self.model.is_empty() {
                params.insert("model".to_string(), JsonValue::String(self.model.clone()));
            }
            self.send_rpc("session/new", &JsonValue::Object(params)).await;
            return;
        }

        // ── session/new response → get sessionId ──────────────────────────
        if self.init_done && !self.session_created && has_result && !has_method {
            let res = msg.get("result").cloned().unwrap_or(JsonValue::Null);
            let session_id = res.get("sessionId").cloned();
            if !session_id.as_ref().is_some_and(is_truthy) {
                self.finish(Some("Devin ACP: session/new returned no sessionId".to_string()), "stop")
                    .await;
                return;
            }
            self.session_id = session_id;
            self.session_created = true;
            // Send the prompt. devin 3000.2.x expects `prompt` (a sequence),
            // not `content` — using `content` returns -32602 "missing field prompt".
            self.prompt_sent = true;
            let params = json!({
                "sessionId": self.session_id.clone().unwrap_or(JsonValue::Null),
                "prompt": [{ "type": "text", "text": self.prompt_text }],
            });
            self.send_rpc("session/prompt", &params).await;
            return;
        }

        // ── session/prompt response (ack / final result) ──────────────────
        if self.session_created && self.prompt_sent && has_result && !has_method {
            // Devin 3000.2.x only resolves session/prompt with the final result
            // (stopReason) after streaming completes. Streaming notifications are
            // handled below; nothing to do here unless we never streamed.
            if !self.role_emitted {
                let res = msg.get("result").filter(|v| !v.is_null());
                let content = extract_result_text(res);
                if !content.is_empty() {
                    self.total_text = content.clone();
                    self.emit_delta(&JsonValue::String(content)).await;
                }
                // JS: `(res && res.stopReason) || ""`
                let stop_reason = res.and_then(|r| r.get("stopReason")).filter(|v| is_truthy(v));
                if stop_reason.is_some_and(|v| v != &JsonValue::String("cancelled".to_string())) {
                    self.finish(None, "stop").await;
                    return;
                }
            }
            return;
        }

        let method = msg.get("method").and_then(JsonValue::as_str).unwrap_or("");

        // ── Permission requests → auto-approve the first allow option ─────
        // Devi asks before running shell/exec tools; as a headless proxy we
        // grant once. (DEVIN_PERMISSION_MODE=bypass usually prevents these,
        // but some tool kinds still prompt, so handle them here too.)
        if method == "session/request_permission" && msg.get("id").is_some() {
            let params = msg.get("params");
            let options: Vec<JsonValue> = params
                .and_then(|p| p.get("options"))
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default();
            // JS: /allow/i pada String(o.kind || "")
            let allow = options
                .iter()
                .find(|o| {
                    let kind = o.get("kind").filter(|v| is_truthy(v)).map(js_tostring).unwrap_or_default();
                    kind.to_lowercase().contains("allow")
                })
                .or_else(|| options.first());
            if let Some(allow) = allow {
                let mut outcome = Map::new();
                outcome.insert("outcome".to_string(), JsonValue::String("selected".to_string()));
                // JS: optionId undefined hilang dari JSON.stringify.
                if let Some(option_id) = allow.get("optionId") {
                    outcome.insert("optionId".to_string(), option_id.clone());
                }
                let response = json!({
                    "jsonrpc": "2.0",
                    "id": msg.get("id").cloned().unwrap_or(JsonValue::Null),
                    "result": { "outcome": outcome },
                });
                let line = format!("{}\n", serde_json::to_string(&response).unwrap_or_default());
                self.write_stdin_raw(line.as_bytes()).await;
            }
            return;
        }

        // ── Agent stopped notification (devin 3000.2.x stop signal) ───────
        if method == "_cognition.ai/agent_stopped" || method == "$/agent_stopped" {
            let params = msg.get("params");
            let cause = params.and_then(|p| p.get("cause"));
            if cause == Some(&JsonValue::String("error".to_string())) {
                // devin uses errorMessage on this notification (not message/error).
                let err_value = first_truthy(&[
                    params.and_then(|p| p.get("errorMessage")),
                    params.and_then(|p| p.get("message")),
                    params.and_then(|p| p.get("error")),
                ]);
                let err_text = err_value.map(js_tostring).unwrap_or_else(|| "Devin agent error".to_string());
                self.finish(Some(err_text), "stop").await;
            } else {
                self.finish(None, "stop").await;
            }
            return;
        }

        // ── Streaming notifications (session/update) ──────────────────────
        if method == "session/update" || method == "$/update" {
            let Some(params) = msg.get("params").filter(|p| is_truthy(p)) else {
                return;
            };
            let params = params.clone();

            // devin 3000.2.x nests the payload under params.update.sessionUpdate;
            // older devin used a flat params.type.
            // JS: `params.update || {}` — nilai falsy menjadi objek kosong.
            let empty_update = JsonValue::Object(Map::new());
            let update = params
                .get("update")
                .filter(|v| is_truthy(v))
                .unwrap_or(&empty_update);
            let update_type: Option<String> = match update.get("sessionUpdate") {
                Some(v) if !v.is_null() => Some(js_tostring(v)),
                _ => params.get("type").map(js_tostring),
            };
            let update_type_str = update_type.as_deref().unwrap_or("");
            // JS: `update.content !== undefined ? update.content : params.content`
            let content_field: Option<JsonValue> = match update.get("content") {
                Some(v) => Some(v.clone()),
                None => params.get("content").cloned(),
            };
            // JS: typeof string ? isi : (content?.text ?? params.delta ?? params.text ?? "")
            let delta_value: JsonValue = match &content_field {
                Some(JsonValue::String(s)) => JsonValue::String(s.clone()),
                Some(other) => other
                    .get("text")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .or_else(|| params.get("delta").filter(|v| !v.is_null()).cloned())
                    .or_else(|| params.get("text").filter(|v| !v.is_null()).cloned())
                    .unwrap_or(JsonValue::String(String::new())),
                None => params
                    .get("delta")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .or_else(|| params.get("text").filter(|v| !v.is_null()).cloned())
                    .unwrap_or(JsonValue::String(String::new())),
            };

            // ── Client-tool bridge: devin calling a tool from our exposed MCP ──
            // ACP title shape: "Calling mcp_<name> from clientTools".
            // tool_call is upsert-by-id: title may only appear on the first event,
            // rawInput on a later tool_call_update. Track pending ids so we don't
            // require both fields on the same notification.
            if self.has_client_tools
                && !self.tool_use_emitted
                && (update_type_str == "tool_call" || update_type_str == "tool_call_update")
            {
                let tc_id_value = update.get("toolCallId").filter(|v| is_truthy(v));
                let tc_id_key = tc_id_value.map(js_tostring);
                if let Some(title) = update.get("title").and_then(JsonValue::as_str) {
                    // JS: title.startsWith("Calling mcp_") && /from clientTools\b/
                    if title.starts_with("Calling mcp_") && has_client_tools_suffix(title) {
                        // JS: /^Calling (mcp_\S+)\b/ lalu fromMcpToolName
                        if let (Some(tc_id), Some(mcp_name)) = (&tc_id_key, parse_calling_mcp_name(title)) {
                            let orig_name = from_mcp_tool_name(&mcp_name);
                            if !orig_name.is_empty() {
                                self.pending_client_tools.insert(tc_id.clone(), orig_name);
                            }
                        }
                    }
                }
                let orig_name = tc_id_key.as_ref().and_then(|k| self.pending_client_tools.get(k)).cloned();
                if let (Some(orig_name), Some(raw_input)) = (orig_name, update.get("rawInput")) {
                    self.tool_use_emitted = true;
                    if let Some(k) = &tc_id_key {
                        self.pending_client_tools.remove(k);
                    }
                    let call_id = tc_id_value.map(js_tostring).unwrap_or_else(|| {
                        let ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis())
                            .unwrap_or(0);
                        format!("call_{ms}")
                    });
                    let raw_input = raw_input.clone();
                    self.emit_tool_use(&orig_name, &raw_input, &call_id).await;
                    self.finish(None, "tool_calls").await;
                    return;
                }
                return;
            }

            if matches!(update_type_str, "agent_message_chunk" | "message_delta" | "text_delta" | "content_delta") {
                // JS: `if (deltaText) emitDelta(deltaText)`
                if is_truthy(&delta_value) {
                    self.emit_delta(&delta_value).await;
                }
            } else if update_type_str == "agent_thought_chunk" {
                // Internal reasoning — not surfaced to the client.
            } else if matches!(update_type_str, "message_stop" | "stop" | "done") {
                self.finish(None, "stop").await;
                return;
            } else if update_type_str == "error" {
                // JS: String(params.message || params.error || "Devin ACP error")
                let err_value = first_truthy(&[params.get("message"), params.get("error")]);
                let err_text = err_value.map(js_tostring).unwrap_or_else(|| "Devin ACP error".to_string());
                self.finish(Some(err_text), "stop").await;
                return;
            }
            return;
        }

        // ── Error responses ───────────────────────────────────────────────
        if let Some(error) = msg.get("error").filter(|v| !v.is_null()) {
            // JS: `Devin ACP error ${msg.error.code}: ${msg.error.message}`
            self.finish(
                Some(format!(
                    "Devin ACP error {}: {}",
                    js_tostring_opt(error.get("code")),
                    js_tostring_opt(error.get("message"))
                )),
                "stop",
            )
            .await;
            return;
        }
    }
}

/// `/from clientTools\b/` JS: substring diikuti batas kata (non-word atau akhir).
fn has_client_tools_suffix(title: &str) -> bool {
    let needle = "from clientTools";
    let mut from = 0usize;
    while let Some(rel) = title[from..].find(needle) {
        let after = from + rel + needle.len();
        match title[after..].chars().next() {
            None => return true,
            Some(ch) => {
                let word = ch.is_ascii_alphanumeric() || ch == '_';
                if !word {
                    return true;
                }
            }
        }
        from = after;
    }
    false
}

/// `/^Calling (mcp_\S+)\b/` JS: tangkap token `mcp_...` sampai batas kata.
fn parse_calling_mcp_name(title: &str) -> Option<String> {
    let rest = title.strip_prefix("Calling ")?;
    if !rest.starts_with("mcp_") {
        return None;
    }
    let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let token = &rest[..token_end];
    // \b: capture berakhir pada word-char terakhir dalam token \S+.
    let trimmed = token.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for DevinCliExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // JS asal selalu men-stream; abaikan `req.stream`.
        let _ = req.stream;
        self.execute_always_streaming(&req.model, &req.body, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // JS asal tidak punya jalur non-stream (execute selalu SSE);
        // delegasikan ke streaming — buffer/konversi SSE->JSON terjadi di
        // hilir chatCore, sama seperti jalur JS.
        let _ = req.stream;
        self.execute_always_streaming(&req.model, &req.body, Some(req.abort.clone()))
            .await
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

/// `extractResultText(result)` JS: ekstrak teks dari result final ACP
/// lintas bentuk umum. JS asal menderef `result.content` tanpa guard —
/// result null/undefined tak terjangkau di praktiknya; di sini aman -> "".
fn extract_result_text(result: Option<&JsonValue>) -> String {
    let Some(result) = result else { return String::new() };
    // { content: "..." }
    if let Some(s) = result.get("content").and_then(JsonValue::as_str) {
        return s.to_string();
    }
    // { text: "..." }
    if let Some(s) = result.get("text").and_then(JsonValue::as_str) {
        return s.to_string();
    }
    // { message: { content: "..." } }
    if let Some(s) = result
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(JsonValue::as_str)
    {
        return s.to_string();
    }
    // { messages: [{ content: "..." }] } — hanya role assistant
    if let Some(msgs) = result.get("messages").and_then(JsonValue::as_array) {
        let parts: Vec<String> = msgs
            .iter()
            .filter(|m| m.get("role").and_then(JsonValue::as_str) == Some("assistant"))
            .map(|m| match m.get("content").filter(|v| is_truthy(v)) {
                Some(v) => js_tostring(v),
                None => String::new(),
            })
            .collect();
        return parts.join("\n");
    }
    String::new()
}

pub fn module_name() -> &'static str {
    "open-sse/executors/devin-cli.js"
}
