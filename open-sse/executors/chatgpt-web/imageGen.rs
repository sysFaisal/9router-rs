//! Port dari 9router `open-sse/executors/chatgpt-web/imageGen.js` (401 baris).
//!
//! Jalur page nyata (`generate_chat_gpt_web_image_on_page`): bridge
//! first-party di-page -> sentinel headers via bridge -> access token sesi
//! in-page -> prepare + conversation SSE picture_v2 in-page -> poll dokumen
//! conversation -> unduh file/attachment in-page sebagai base64. Meniru
//! upstream persis: upstream TIDAK mengetik ke composer — seluruh pipeline
//! berjalan sebagai fetch in-page dengan kredensial page yang login.
//! Navigasi ke chatgpt.com adalah tugas pemanggil (`session.start()`).
//!
//! ponytail (deviasi port CDP, terdokumentasi):
//! - Exception in-page di CDP disanitasi pool menjadi generik, jadi tahap
//!   yang upstream melempar dengan status HTTP mengembalikan objek
//!   `{status, stage}` terstruktur; Rust memetakannya ke pesan upstream
//!   yang sama (hanya angka status, tanpa nilai). `errorText` policy dari
//!   poll hanya dicocokkan di Rust, tidak pernah masuk error/log.
//! - Access token sesi hanya hidup sebagai argumen evaluate in-page
//!   (persis upstream, yang juga memegang token di Node) — tidak pernah
//!   di-log.
//! - Unduh upstream memakai fetch -> blob -> `String.fromCharCode` chunked
//!   -> `btoa` (bukan FileReader); dipertahankan apa adanya.
//! Fungsi page-less lama `generate_chat_gpt_web_image` dipertahankan
//! fail-closed untuk kompatibilitas test/pemanggil lama. Jalur HTTP yang
//! setara ada di `imageGenHttp.rs` (dipakai executor sebagai jalur utama).
//! Token abort dipasang di poll (`poll_conversation_images`: cek kepala
//! loop + race initial/interval sleep, error konstan "Request
//! aborted"); token kini diteruskan pemanggil media HTTP
//! (`ImageOptions.abort` di imageGenerationCore -> adapter
//! imageProviders chatgpt-web -> `generate_media` executor ->
//! `generate_chat_gpt_web_image_on_page` di file ini); `None` hanya
//! pemanggil non-HTTP/test.

#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value as JsonValue};

use super::firstParty::{
    ensure_first_party_bridge, ensure_first_party_bridge_on_page, FIRST_PARTY_BRIDGE_KEY,
    FIRST_PARTY_PAGE_UNAVAILABLE,
};
use super::imageGenHttp::ImageConversationIds;
use crate::open_sse_services_browser_pool::CdpContextHandle;

/// `MAX_SSE_BYTES` asal.
pub const MAX_SSE_BYTES: usize = 16 * 1024 * 1024;
/// `MAX_CONVERSATION_BYTES` asal.
pub const MAX_CONVERSATION_BYTES: usize = 32 * 1024 * 1024;
/// `POLL_INITIAL_WAIT_MS` asal.
pub const POLL_INITIAL_WAIT_MS: u64 = 8_000;
/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 5_000;
/// `POLL_TIMEOUT_MS` asal.
pub const POLL_TIMEOUT_MS: u64 = 240_000;

/// Pesan generik tahap sentinel (konstan upstream, tanpa nilai).
const ERR_BRIDGE_INCOMPLETE: &str = "ChatGPT Web first-party challenge bridge is incomplete";
/// Pesan generik tahap token sesi (konstan upstream, tanpa nilai).
const ERR_SESSION_UNAVAILABLE: &str = "ChatGPT Web browser session is unavailable";
/// Pesan generik tahap conversation (values-free).
const ERR_RUN_CONVERSATION: &str = "ChatGPT image conversation failed in page";
/// Pesan generik kegagalan evaluate poll (values-free).
const ERR_POLL: &str = "ChatGPT image conversation poll failed in page";
/// Pesan generik kegagalan evaluate unduh (values-free).
const ERR_DOWNLOAD: &str = "ChatGPT image download failed in page";
/// Pesan abort konstan (values-free; tanpa token/URL/prompt).
const ERR_ABORTED: &str = "Request aborted";

/// Pola content-policy asal (direplikasi sebagai cek substring manual di
/// `imageGenHttp.rs::content_policy_match`; dipertahankan di sini sebagai
/// dokumentasi konstanta).
pub const CONTENT_POLICY_NEEDLES: &[&str] = &[
    "content policy",
    "violate",
    "violated",
    "violation",
    "can't create",
    "cannot create",
    "i can't generate",
    "i cannot generate",
    "not able to create",
    "unable to create",
    "safety",
];

/// `ChatGptWebImageError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatGptWebImageError {
    pub message: String,
    pub status: Option<u16>,
}

impl ChatGptWebImageError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        ChatGptWebImageError {
            message: message.into(),
            status: Some(status),
        }
    }
}

impl std::fmt::Display for ChatGptWebImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ChatGptWebImageError {}

/// Argumen `generateChatGptWebImage(page, {prompt, sizeHint, signal, log})` asal.
#[derive(Debug, Clone)]
pub struct GenerateImageOptions {
    pub prompt: String,
    pub size_hint: Option<String>,
}

/// `generateChatGptWebImage(page, options)` asal — fail-closed tanpa page.
pub async fn generate_chat_gpt_web_image(
    options: &GenerateImageOptions,
) -> Result<(String, String), String> {
    let _ = ensure_first_party_bridge().await?;
    let _ = options;
    Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
}

// ---------------------------------------------------------------------------
// Source JS in-page (konstanta Rust; input pemanggil hanya lewat arg
// `evaluate_with_arg` yang diserialisasi — tidak pernah string-concat).
// ---------------------------------------------------------------------------

/// `sentinelHeaders(page)` asal: header sentinel via bridge page.
pub const SENTINEL_HEADERS_FN_SOURCE: &str = r##"async (bridgeKey) => {
    const root = globalThis;
    const bridge = root[bridgeKey];
    const legacyReady = [
      bridge?.finalizeRequirements,
      bridge?.proofManager?.getEnforcementToken,
      bridge?.turnstileManager?.getEnforcementToken,
      bridge?.buildSentinelHeaders,
    ].every((member) => typeof member === "function");
    const resolverReady =
      typeof bridge?.resolveIntegrity === "function" &&
      typeof bridge?.requestClient?.safePost === "function";
    if (!legacyReady && !resolverReady) {
      throw new Error("ChatGPT Web first-party challenge bridge is incomplete");
    }
    if (resolverReady) {
      const integrity = await bridge.resolveIntegrity(async (proof) =>
        bridge.requestClient.safePost("/sentinel/chat-requirements/prepare", {
          requestBody: { p: proof },
        })
      );
      return { ...(integrity?.headers ?? {}) };
    }
    const requirements = await bridge.finalizeRequirements(false, "none");
    const [proof, turnstile] = await Promise.all([
      bridge.proofManager.getEnforcementToken(requirements, { forceSync: true }),
      bridge.turnstileManager.getEnforcementToken(requirements),
    ]);
    return bridge.buildSentinelHeaders(requirements, turnstile, proof, null, null, null);
  }"##;

/// `pageAccessToken(page)` asal — hasil terstruktur `{status, accessToken}`
/// (lihat header modul soal deviasi exception CDP).
pub const PAGE_ACCESS_TOKEN_FN_SOURCE: &str = r##"async () => {
    const response = await fetch("/api/auth/session", { credentials: "include" });
    if (!response.ok) return { status: response.status, accessToken: "" };
    const session = await response.json().catch(() => null);
    return {
      status: 200,
      accessToken: typeof session?.accessToken === "string" ? session.accessToken : "",
    };
  }"##;

/// `runImageConversation(page, prompt, {sizeHint})` asal — prepare lalu
/// conversation SSE picture_v2 dengan deadline 90s, lalu scrape id.
/// Kegagalan HTTP mengembalikan `{status, stage}` (lihat header modul).
pub const RUN_IMAGE_CONVERSATION_FN_SOURCE: &str = r##"async (__arg) => {
      const authHeaders = { ...__arg.headers, Authorization: `Bearer ${__arg.accessToken}` };
      const prompt = __arg.prompt;
      const sizeHint = __arg.sizeHint;
      const maxBytes = __arg.maxBytes;
      const empty = (status, stage) => ({ status, stage, conversationId: "", fileIds: [], sedimentIds: [] });

      const readBody = async (response, limit) => {
        const reader = response.body?.getReader();
        if (!reader) return "";
        const decoder = new TextDecoder();
        const chunks = [];
        let total = 0;
        try {
          for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            if (!value) continue;
            total += value.byteLength;
            if (total > limit) {
              await reader.cancel().catch(() => {});
              throw new Error(`response exceeded ${limit} bytes`);
            }
            chunks.push(decoder.decode(value, { stream: true }));
          }
          chunks.push(decoder.decode());
        } finally {
          try {
            reader.releaseLock();
          } catch {}
        }
        return chunks.join("");
      };
      const fetchWithTimeout = async (url, options, timeoutMs) => {
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), timeoutMs);
        try {
          return await fetch(url, { ...options, signal: controller.signal });
        } finally {
          clearTimeout(timer);
        }
      };

      // 1. prepare → conduit token
      const prepareResponse = await fetchWithTimeout("/backend-api/f/conversation/prepare", {
        method: "POST",
        credentials: "include",
        headers: { ...authHeaders, "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({ action: "next", fork_from_shared_post: false, parent_message_id: crypto.randomUUID(), model: "auto", client_prepare_state: "success", timezone_offset_min: new Date().getTimezoneOffset(), timezone: Intl.DateTimeFormat().resolvedOptions().timeZone, conversation_mode: { kind: "primary_assistant" }, system_hints: ["picture_v2"], partial_query: { id: crypto.randomUUID(), author: { role: "user" }, content: { content_type: "text", parts: [prompt] } }, supports_buffering: true, supported_encodings: ["v1"], client_contextual_info: { app_name: "chatgpt.com" } }),
      }, 60000);
      if (!prepareResponse.ok) {
        return empty(prepareResponse.status, "prepare");
      }
      const prepareJson = await prepareResponse.json();
      const conduitToken = prepareJson.conduit_token || "";

      // 2. conversation SSE — run the generation. The stream can stay open for
      // the whole generation (progress keepalives), so it is read under a hard
      // deadline: capture the conversation id + any ids seen so far, then abort
      // and let the conversation-document poll below finish the job.
      const sseDeadlineMs = 90000;
      const text = sizeHint ? `${prompt} (aspect ratio ${sizeHint})` : prompt;
      const sseController = new AbortController();
      const sseTimer = setTimeout(() => sseController.abort(), sseDeadlineMs);
      let sseText = "";
      try {
        const conversationResponse = await fetch("/backend-api/f/conversation", {
          method: "POST",
          credentials: "include",
          signal: sseController.signal,
          headers: {
            ...authHeaders,
            "Content-Type": "application/json",
            Accept: "text/event-stream",
            "X-Conduit-Token": conduitToken,
            "X-Oai-Turn-Trace-Id": crypto.randomUUID(),
          },
          body: JSON.stringify({ action: "next", messages: [{ id: crypto.randomUUID(), author: { role: "user" }, create_time: Date.now() / 1000, content: { content_type: "text", parts: [text] }, metadata: { developer_mode_connector_ids: [], selected_github_repos: [], selected_all_github_repos: false, system_hints: ["picture_v2"], serialization_metadata: { custom_symbol_offsets: [] } } }], parent_message_id: crypto.randomUUID(), model: "auto", client_prepare_state: "sent", timezone_offset_min: new Date().getTimezoneOffset(), timezone: Intl.DateTimeFormat().resolvedOptions().timeZone, conversation_mode: { kind: "primary_assistant" }, enable_message_followups: true, system_hints: ["picture_v2"], supports_buffering: true, supported_encodings: ["v1"], client_contextual_info: { is_dark_mode: false, time_since_loaded: 1200, page_height: 1072, page_width: 1724, pixel_ratio: 1.2, screen_height: 1440, screen_width: 2560, app_name: "chatgpt.com" }, paragen_cot_summary_display_override: "allow", force_parallel_switch: "auto" }),
        });
        if (!conversationResponse.ok) {
          const status = conversationResponse.status;
          await conversationResponse.body?.cancel().catch(() => {});
          return empty(status, "conversation");
        }
        // Early-exit read: stop as soon as the deadline fires (the abort
        // rejects the pending read) — partial text is enough for id scraping.
        try {
          sseText = await readBody(conversationResponse, maxBytes);
        } catch (error) {
          const message = String(error?.message || "");
          if (/exceeded/.test(message)) return empty(413, "conversation-size");
          if (!sseController.signal.aborted) throw error;
        }
      } finally {
        clearTimeout(sseTimer);
        sseController.abort();
      }

      // 3. extract conversation id + any ids already visible in the stream
      const conversationId = (sseText.match(/"conversation_id"\s*:\s*"([0-9a-f-]{36})"/) || [])[1] || "";
      const fileIds = [];
      const sedimentIds = [];
      const addUnique = (list, value) => {
        if (value && !list.includes(value)) list.push(value);
      };
      for (const match of sseText.matchAll(/file-service:\/\/([A-Za-z0-9_-]+)/g)) addUnique(fileIds, match[1]);
      for (const match of sseText.matchAll(/\bfile_00000000[a-f0-9]{24}\b/g)) addUnique(fileIds, match[0]);
      for (const match of sseText.matchAll(/sediment:\/\/([A-Za-z0-9_-]+)/g)) addUnique(sedimentIds, match[1]);
      return { status: 200, conversationId, fileIds, sedimentIds };
    }"##;

/// `pollConversationImages` asal — satu putaran poll dokumen conversation.
/// Hasil `{status}` / `{status: 200, fileIds, sedimentIds, errorText}`.
pub const POLL_CONVERSATION_FN_SOURCE: &str = r##"async (__arg) => {
        const accessToken = __arg.accessToken;
        const conversationId = __arg.conversationId;
        const maxBytes = __arg.maxBytes;
        const fetchWithTimeout = async (url, options, timeoutMs) => {
          const controller = new AbortController();
          const timer = setTimeout(() => controller.abort(), timeoutMs);
          try {
            return await fetch(url, { ...options, signal: controller.signal });
          } finally {
            clearTimeout(timer);
          }
        };
        const response = await fetchWithTimeout(`/backend-api/conversation/${conversationId}`, {
          credentials: "include",
          headers: { Authorization: `Bearer ${accessToken}`, Accept: "application/json" },
        }, 30000);
        if (!response.ok) return { status: response.status };
        const declared = Number(response.headers.get("content-length") ?? "0");
        if (declared > maxBytes) return { status: 413 };
        const text = await response.text();
        if (text.length > maxBytes) return { status: 413 };
        let data;
        try {
          data = JSON.parse(text);
        } catch {
          return { status: 502 };
        }

        const fileIds = [];
        const sedimentIds = [];
        const addUnique = (list, value) => {
          if (value && !list.includes(value)) list.push(value);
        };
        const hasAssetPointer = (value) => {
          if (Array.isArray(value)) return value.some(hasAssetPointer);
          if (value && typeof value === "object") {
            if (String(value.content_type || "") === "image_asset_pointer") return true;
            const pointer = String(value.asset_pointer || "");
            if (pointer.startsWith("file-service://") || pointer.startsWith("sediment://")) return true;
            return Object.values(value).some(hasAssetPointer);
          }
          return false;
        };
        const collectIds = (value) => {
          if (typeof value === "string") {
            for (const match of value.matchAll(/file-service:\/\/([A-Za-z0-9_-]+)/g)) addUnique(fileIds, match[1]);
            for (const match of value.matchAll(/\bfile_00000000[a-f0-9]{24}\b/g)) addUnique(fileIds, match[0]);
            for (const match of value.matchAll(/sediment:\/\/([A-Za-z0-9_-]+)/g)) addUnique(sedimentIds, match[1]);
            return;
          }
          if (Array.isArray(value)) {
            value.forEach(collectIds);
            return;
          }
          if (value && typeof value === "object") {
            Object.values(value).forEach(collectIds);
          }
        };

        let errorText = "";
        const mapping = data.mapping || {};
        for (const node of Object.values(mapping)) {
          const message = (node || {}).message || {};
          const role = String(message.author?.role || "").toLowerCase();
          if (role !== "tool" && role !== "assistant") continue;
          const metadata = message.metadata || {};
          const isImageGen = metadata.async_task_type === "image_gen";
          const hasPointer = hasAssetPointer(message.content) || hasAssetPointer(metadata);
          if (role === "assistant" && !isImageGen && !hasPointer) continue;
          collectIds({ content: message.content, metadata });
          if (role === "assistant" && metadata.is_error && message.content?.content_type === "text") {
            const parts = Array.isArray(message.content.parts) ? message.content.parts : [];
            const joined = parts.filter((p) => typeof p === "string").join("");
            if (joined) errorText = joined.slice(0, 300);
          }
        }
        return { status: 200, fileIds, sedimentIds, errorText };
      }"##;

/// `downloadGeneratedImage` asal untuk file id: endpoint unduh -> URL ->
/// blob -> base64 chunked. Hasil `{status, mime?, b64?}`.
pub const DOWNLOAD_FILE_FN_SOURCE: &str = r##"async (__arg) => {
        const accessToken = __arg.accessToken;
        const fileId = __arg.fileId;
        const fetchWithTimeout = async (url, options, timeoutMs) => {
          const controller = new AbortController();
          const timer = setTimeout(() => controller.abort(), timeoutMs);
          try {
            return await fetch(url, { ...options, signal: controller.signal });
          } finally {
            clearTimeout(timer);
          }
        };
        const response = await fetchWithTimeout(`/backend-api/files/${fileId}/download`, {
          credentials: "include",
          headers: { Authorization: `Bearer ${accessToken}`, Accept: "application/json" },
        }, 60000);
        if (!response.ok) return { status: response.status };
        const data = await response.json();
        const url = data.download_url || data.url || "";
        if (!url) return { status: 404 };
        const binary = await fetchWithTimeout(url, {}, 90000);
        if (!binary.ok) return { status: binary.status };
        const blob = await binary.blob();
        const buf = new Uint8Array(await blob.arrayBuffer());
        let s = "";
        for (let i = 0; i < buf.length; i += 0x8000) {
          s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
        }
        return { status: 200, mime: blob.type || "image/png", b64: btoa(s) };
      }"##;

/// `downloadGeneratedImage` asal untuk sediment id: endpoint attachment
/// unduh -> URL -> blob -> base64 chunked. Hasil `{status, mime?, b64?}`.
pub const DOWNLOAD_SEDIMENT_FN_SOURCE: &str = r##"async (__arg) => {
        const accessToken = __arg.accessToken;
        const conversationId = __arg.conversationId;
        const sedimentId = __arg.sedimentId;
        const fetchWithTimeout = async (url, options, timeoutMs) => {
          const controller = new AbortController();
          const timer = setTimeout(() => controller.abort(), timeoutMs);
          try {
            return await fetch(url, { ...options, signal: controller.signal });
          } finally {
            clearTimeout(timer);
          }
        };
        const response = await fetchWithTimeout(
          `/backend-api/conversation/${conversationId}/attachment/${sedimentId}/download`,
          {
            credentials: "include",
            headers: { Authorization: `Bearer ${accessToken}`, Accept: "application/json" },
          },
          60000
        );
        if (!response.ok) return { status: response.status };
        const data = await response.json();
        const url = data.download_url || data.url || "";
        if (!url) return { status: 404 };
        const binary = await fetchWithTimeout(url, {}, 90000);
        if (!binary.ok) return { status: binary.status };
        const blob = await binary.blob();
        const buf = new Uint8Array(await blob.arrayBuffer());
        let s = "";
        for (let i = 0; i < buf.length; i += 0x8000) {
          s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
        }
        return { status: 200, mime: blob.type || "image/png", b64: btoa(s) };
      }"##;

// ---------------------------------------------------------------------------
// Builder arg + parser hasil murni (unit-testable tanpa page).
// ---------------------------------------------------------------------------

fn build_run_image_conversation_arg(
    access_token: &str,
    headers: &JsonValue,
    prompt: &str,
    size_hint: Option<&str>,
) -> JsonValue {
    json!({
        "accessToken": access_token,
        "headers": headers,
        "prompt": prompt,
        "sizeHint": size_hint,
        "maxBytes": MAX_SSE_BYTES,
    })
}

fn build_poll_conversation_arg(access_token: &str, conversation_id: &str) -> JsonValue {
    json!({
        "accessToken": access_token,
        "conversationId": conversation_id,
        "maxBytes": MAX_CONVERSATION_BYTES,
    })
}

fn build_download_file_arg(access_token: &str, file_id: &str) -> JsonValue {
    json!({"accessToken": access_token, "fileId": file_id})
}

fn build_download_sediment_arg(
    access_token: &str,
    conversation_id: &str,
    sediment_id: &str,
) -> JsonValue {
    json!({
        "accessToken": access_token,
        "conversationId": conversation_id,
        "sedimentId": sediment_id,
    })
}

fn string_vec(value: &JsonValue, field: &str) -> Vec<String> {
    value
        .get(field)
        .and_then(JsonValue::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Parse `{status, accessToken}` in-page: status bukan 200 -> pesan sesi
/// tak tersedia asal; token kosong -> pesan tanpa token asal.
fn parse_page_access_token(value: &JsonValue) -> Result<String, String> {
    if value.get("status").and_then(JsonValue::as_u64) != Some(200) {
        return Err(ERR_SESSION_UNAVAILABLE.to_string());
    }
    match value.get("accessToken").and_then(JsonValue::as_str) {
        Some(token) if !token.is_empty() => Ok(token.to_string()),
        _ => Err("ChatGPT Web browser session has no access token".to_string()),
    }
}

/// Parse hasil run conversation: `{status, stage}` kegagalan menjadi pesan
/// status upstream (angka saja); sukses menjadi daftar id.
fn parse_image_conversation_ids(value: &JsonValue) -> Result<ImageConversationIds, String> {
    let stage = value.get("stage").and_then(JsonValue::as_str).unwrap_or("");
    let status = value.get("status").and_then(JsonValue::as_u64).unwrap_or(0);
    if stage == "prepare" {
        return Err(format!("prepare failed with status {status}"));
    }
    if stage == "conversation" || stage == "conversation-size" {
        return Err(format!("conversation failed with status {status}"));
    }
    Ok(ImageConversationIds {
        conversation_id: value
            .get("conversationId")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        file_ids: string_vec(value, "fileIds"),
        sediment_ids: string_vec(value, "sedimentIds"),
    })
}

/// Parse hasil unduh satu id: hanya status 200 + b64 non-kosong yang lolos;
/// mime kosong/absen default `image/png` asal.
fn parse_download_result(value: &JsonValue) -> Option<(String, String)> {
    if value.get("status").and_then(JsonValue::as_u64) != Some(200) {
        return None;
    }
    let b64 = value.get("b64").and_then(JsonValue::as_str).filter(|s| !s.is_empty())?;
    let mime = value
        .get("mime")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("image/png");
    Some((b64.to_string(), mime.to_string()))
}

/// Cek content-policy atas `errorText` poll (direplikasi dari
/// `imageGenHttp.rs::content_policy_match`); teksnya tidak pernah diteruskan.
fn content_policy_match(text: &str) -> bool {
    let lower = text.to_lowercase();
    CONTENT_POLICY_NEEDLES.iter().any(|needle| lower.contains(needle))
}

// ---------------------------------------------------------------------------
// Tahap page (CDP `evaluate_with_arg`; semua error values-free).
// ---------------------------------------------------------------------------

/// `sentinelHeaders(page)` asal via CDP.
async fn sentinel_headers(page: &CdpContextHandle) -> Result<JsonValue, String> {
    let value = page
        .evaluate_with_arg(
            SENTINEL_HEADERS_FN_SOURCE.to_string(),
            json!(FIRST_PARTY_BRIDGE_KEY),
        )
        .await
        .map_err(|_| ERR_BRIDGE_INCOMPLETE.to_string())?;
    if !value.is_object() {
        return Err(ERR_BRIDGE_INCOMPLETE.to_string());
    }
    Ok(value)
}

/// `pageAccessToken(page)` asal via CDP.
async fn page_access_token(page: &CdpContextHandle) -> Result<String, String> {
    let value = page
        .evaluate_with_arg(PAGE_ACCESS_TOKEN_FN_SOURCE.to_string(), JsonValue::Null)
        .await
        .map_err(|_| ERR_SESSION_UNAVAILABLE.to_string())?;
    parse_page_access_token(&value)
}

/// `runImageConversation(page, prompt, {sizeHint})` asal via CDP.
async fn run_image_conversation(
    page: &CdpContextHandle,
    access_token: &str,
    headers: &JsonValue,
    options: &GenerateImageOptions,
) -> Result<ImageConversationIds, String> {
    let arg = build_run_image_conversation_arg(
        access_token,
        headers,
        &options.prompt,
        options.size_hint.as_deref(),
    );
    let value = page
        .evaluate_with_arg(RUN_IMAGE_CONVERSATION_FN_SOURCE.to_string(), arg)
        .await
        .map_err(|_| ERR_RUN_CONVERSATION.to_string())?;
    parse_image_conversation_ids(&value)
}

/// Jeda poll yang bisa diinterupsi token abort — pola `base.rs`
/// `sleep_or_abort`. `abort: None` = sleep polos (perilaku lama).
async fn sleep_or_abort(
    wait_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err(ERR_ABORTED.to_string()),
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => Ok(()),
        },
        None => {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            Ok(())
        }
    }
}

/// `pollConversationImages(page, accessToken, conversationId, initial, ...)`
/// asal: tunggu awal, lalu poll tiap interval sampai id muncul, policy
/// menolak, atau timeout asal.
async fn poll_conversation_images(
    page: &CdpContextHandle,
    access_token: &str,
    conversation_id: &str,
    initial: &ImageConversationIds,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<ImageConversationIds, String> {
    let started = std::time::Instant::now();
    let mut file_ids = initial.file_ids.clone();
    let mut sediment_ids = initial.sediment_ids.clone();
    if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
        return Err(ERR_ABORTED.to_string());
    }
    sleep_or_abort(POLL_INITIAL_WAIT_MS, abort).await?;
    while started.elapsed() <= Duration::from_millis(POLL_TIMEOUT_MS) {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(ERR_ABORTED.to_string());
        }
        let arg = build_poll_conversation_arg(access_token, conversation_id);
        let polled = page
            .evaluate_with_arg(POLL_CONVERSATION_FN_SOURCE.to_string(), arg)
            .await
            .map_err(|_| ERR_POLL.to_string())?;
        let status = polled.get("status").and_then(JsonValue::as_u64).unwrap_or(0);
        if status != 200 {
            tracing::debug!(target: "CGPT-WEB-IMG", "conversation poll status {status}, retrying");
        } else {
            for id in string_vec(&polled, "fileIds") {
                if !file_ids.contains(&id) {
                    file_ids.push(id);
                }
            }
            for id in string_vec(&polled, "sedimentIds") {
                if !sediment_ids.contains(&id) {
                    sediment_ids.push(id);
                }
            }
            if !file_ids.is_empty() || !sediment_ids.is_empty() {
                return Ok(ImageConversationIds {
                    conversation_id: conversation_id.to_string(),
                    file_ids: file_ids.into_iter().filter(|id| id != "file_upload").collect(),
                    sediment_ids,
                });
            }
            let error_text = polled.get("errorText").and_then(JsonValue::as_str).unwrap_or("");
            if !error_text.is_empty() && content_policy_match(error_text) {
                return Err(ChatGptWebImageError::new(
                    "ChatGPT refused the image request (content policy)",
                    400,
                )
                .message);
            }
        }
        sleep_or_abort(POLL_INTERVAL_MS, abort).await?;
    }
    Err(ChatGptWebImageError::new("ChatGPT image generation timed out", 504).message)
}

/// `downloadGeneratedImage(page, accessToken, conversationId, ids)` asal:
/// coba tiap file id lalu tiap sediment id sampai satu unduhan berhasil.
async fn download_generated_image(
    page: &CdpContextHandle,
    access_token: &str,
    conversation_id: &str,
    ids: &ImageConversationIds,
) -> Result<(String, String), String> {
    for file_id in &ids.file_ids {
        let arg = build_download_file_arg(access_token, file_id);
        let value = page
            .evaluate_with_arg(DOWNLOAD_FILE_FN_SOURCE.to_string(), arg)
            .await
            .map_err(|_| ERR_DOWNLOAD.to_string())?;
        if let Some(media) = parse_download_result(&value) {
            return Ok(media);
        }
    }
    for sediment_id in &ids.sediment_ids {
        let arg = build_download_sediment_arg(access_token, conversation_id, sediment_id);
        let value = page
            .evaluate_with_arg(DOWNLOAD_SEDIMENT_FN_SOURCE.to_string(), arg)
            .await
            .map_err(|_| ERR_DOWNLOAD.to_string())?;
        if let Some(media) = parse_download_result(&value) {
            return Ok(media);
        }
    }
    Err(ChatGptWebImageError::new(
        "ChatGPT image generation produced no downloadable file",
        502,
    )
    .message)
}

/// `generateChatGptWebImage(page, options)` asal via CDP: ensure bridge ->
/// sentinel -> token -> run conversation -> (poll bila id belum ada) ->
/// unduh. Pemanggil wajib sudah menjalankan `session.start()` (navigasi +
/// verifikasi origin first-party) pada page yang sama.
pub async fn generate_chat_gpt_web_image_on_page(
    page: &Arc<CdpContextHandle>,
    options: &GenerateImageOptions,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<(String, String), String> {
    if options.prompt.trim().is_empty() {
        return Err("prompt is required for image generation".to_string());
    }
    ensure_first_party_bridge_on_page(page.clone()).await?;
    let headers = sentinel_headers(page).await?;
    let access_token = page_access_token(page).await?;
    let initial = run_image_conversation(page, &access_token, &headers, options).await?;
    if initial.conversation_id.is_empty()
        && initial.file_ids.is_empty()
        && initial.sediment_ids.is_empty()
    {
        return Err(ChatGptWebImageError::new(
            "ChatGPT image conversation produced no conversation id",
            502,
        )
        .message);
    }
    // Asal mengambil token sesi segar sesudah run untuk poll + unduh.
    let access_token = page_access_token(page).await?;
    let ids = if !initial.file_ids.is_empty() || !initial.sediment_ids.is_empty() {
        initial.clone()
    } else {
        poll_conversation_images(page, &access_token, &initial.conversation_id, &initial, &abort).await?
    };
    download_generated_image(page, &access_token, &initial.conversation_id, &ids).await
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/imageGen.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn image_gen_fails_closed() {
        let err = generate_chat_gpt_web_image(&GenerateImageOptions {
            prompt: "a cat".into(),
            size_hint: None,
        })
        .await
        .unwrap_err();
        assert!(err.contains("browser page"), "{err}");
    }

    #[test]
    fn run_conversation_arg_shape() {
        let arg = build_run_image_conversation_arg("tok", &json!({"X-Test": "1"}), "a cat", Some("16:9"));
        assert_eq!(arg["accessToken"], "tok");
        assert_eq!(arg["headers"]["X-Test"], "1");
        assert_eq!(arg["prompt"], "a cat");
        assert_eq!(arg["sizeHint"], "16:9");
        assert_eq!(arg["maxBytes"].as_u64(), Some(MAX_SSE_BYTES as u64));
        let arg = build_run_image_conversation_arg("tok", &json!({}), "a cat", None);
        assert!(arg["sizeHint"].is_null(), "{arg}");
    }

    #[test]
    fn poll_and_download_arg_shapes() {
        let poll = build_poll_conversation_arg("tok", "conv-1");
        assert_eq!(poll["conversationId"], "conv-1");
        assert_eq!(poll["maxBytes"].as_u64(), Some(MAX_CONVERSATION_BYTES as u64));
        assert_eq!(build_download_file_arg("tok", "f1")["fileId"], "f1");
        let sed = build_download_sediment_arg("tok", "conv-1", "s1");
        assert_eq!(sed["conversationId"], "conv-1");
        assert_eq!(sed["sedimentId"], "s1");
    }

    #[test]
    fn parse_token_outcomes() {
        assert_eq!(
            parse_page_access_token(&json!({"status": 200, "accessToken": "abc"})).unwrap(),
            "abc"
        );
        assert_eq!(
            parse_page_access_token(&json!({"status": 403, "accessToken": ""})).unwrap_err(),
            ERR_SESSION_UNAVAILABLE
        );
        assert_eq!(
            parse_page_access_token(&json!({"status": 200, "accessToken": ""})).unwrap_err(),
            "ChatGPT Web browser session has no access token"
        );
    }

    #[test]
    fn parse_run_ids_and_stage_errors() {
        let ids = parse_image_conversation_ids(&json!({
            "status": 200, "conversationId": "c1", "fileIds": ["f1"], "sedimentIds": ["s1"]
        }))
        .unwrap();
        assert_eq!(ids.conversation_id, "c1");
        assert_eq!(ids.file_ids, vec!["f1".to_string()]);
        assert_eq!(ids.sediment_ids, vec!["s1".to_string()]);
        assert_eq!(
            parse_image_conversation_ids(&json!({"status": 429, "stage": "prepare"})).unwrap_err(),
            "prepare failed with status 429"
        );
        assert_eq!(
            parse_image_conversation_ids(&json!({"status": 503, "stage": "conversation"})).unwrap_err(),
            "conversation failed with status 503"
        );
        assert_eq!(
            parse_image_conversation_ids(&json!({"status": 413, "stage": "conversation-size"})).unwrap_err(),
            "conversation failed with status 413"
        );
    }

    #[test]
    fn parse_download_outcomes() {
        assert_eq!(
            parse_download_result(&json!({"status": 200, "mime": "image/webp", "b64": "AA=="})),
            Some(("AA==".to_string(), "image/webp".to_string()))
        );
        assert_eq!(
            parse_download_result(&json!({"status": 200, "b64": "AA=="})),
            Some(("AA==".to_string(), "image/png".to_string()))
        );
        assert_eq!(parse_download_result(&json!({"status": 404})), None);
        assert_eq!(parse_download_result(&json!({"status": 200, "b64": ""})), None);
    }

    #[test]
    fn policy_match_and_script_sources() {
        assert!(content_policy_match("This violates safety"));
        assert!(!content_policy_match("a nice cat"));
        assert!(SENTINEL_HEADERS_FN_SOURCE.contains("bridgeKey"));
        assert!(PAGE_ACCESS_TOKEN_FN_SOURCE.contains("/api/auth/session"));
        assert!(RUN_IMAGE_CONVERSATION_FN_SOURCE.contains("/backend-api/f/conversation/prepare"));
        assert!(RUN_IMAGE_CONVERSATION_FN_SOURCE.contains("picture_v2"));
        assert!(POLL_CONVERSATION_FN_SOURCE.contains("/backend-api/conversation/"));
        assert!(DOWNLOAD_FILE_FN_SOURCE.contains("/backend-api/files/"));
        assert!(DOWNLOAD_SEDIMENT_FN_SOURCE.contains("/attachment/"));
    }
}
