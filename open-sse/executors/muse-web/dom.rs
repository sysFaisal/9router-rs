//! Port dari 9router `open-sse/executors/muse-web/dom.js`.
//!
//! Selector DOM dan script in-page untuk web client muse.ai. Semua pengetahuan
//! tentang struktur halaman ada di sini; script mengembalikan nilai yang bisa
//! diserialisasi JSON dan tidak pernah throw (error dilaporkan di payload).
//!
//! Konstanta selector/hint dan constructor script
//! (`fill_input_script`/`attach_file_script`/`fetch_as_base64_script`)
//! adalah fungsi murni string — diport 1:1, termasuk interpolasi `q()` =
//! `JSON.stringify` JS. Executor (`muse-web.rs`) menjalankan script ini
//! di halaman nyata lewat seam pool CDP
//! (`CdpContextHandle::evaluate`/`evaluate_with_arg`), persis titik
//! `page.evaluate` asal.
//!
//! Tambahan port (bukan asal): `SUBMIT_ENTER` (fallback Enter sintetis
//! untuk `page.keyboard.press`, lihat ponytail header `muse-web.rs`),
//! `SEED_COOKIES_FN` + `cookie_assignment` (reseed cookie hasil rotasi
//! via `document.cookie`, padanan `context.addCookies` asal lewat seam
//! evaluate yang tersedia).
//!
//! Nama mengikuti mapping JS: `fillInputScript -> fill_input_script`,
//! `attachFileScript -> attach_file_script`, `fetchAsBase64Script ->
//! fetch_as_base64_script`, `q -> q`. Konstanta `PAGE_STATE`/`CHAT_STATE`/
//! `DENY_APPROVALS`/`LAST_BUBBLE_MEDIA`/`CLICK_SEND`/`INPUT_EMPTY` tetap nama
//! asal (dipakai sebagai argumen `page.evaluate` di asal).

#![allow(dead_code)]

/// `INPUT` asal.
pub const INPUT: &str = "textarea";
/// `AGENT_BUBBLE` asal.
pub const AGENT_BUBBLE: &str = "div[class*=\"hatch-agent-bubble-bg\"]";
/// `ATTACHMENT` asal.
pub const ATTACHMENT: &str = "[data-testid^=\"hatch-chat-attachment-presentation-\"]";
/// `STOP_BUTTON` asal.
pub const STOP_BUTTON: &str = "button[aria-label*=\"Stop\" i]";
/// `APPROVAL_CARD` asal.
pub const APPROVAL_CARD: &str = "[data-testid=\"hatch-inline-approval-card\"]";
/// `FILE_INPUT` asal.
pub const FILE_INPUT: &str = "input[type=\"file\"]";

/// `LOGIN_HINTS` asal.
pub const LOGIN_HINTS: &[&str] = &["log in", "sign in", "create an account", "use another account"];
/// `QUOTA_HINTS` asal.
pub const QUOTA_HINTS: &[&str] = &["out of credits", "usage limit", "limit reached", "token limit"];
/// `STALL_HINTS` asal.
pub const STALL_HINTS: &[&str] = &["Still sending", "Connecting..."];

/// `q(value)` asal: `JSON.stringify` — quote aman untuk interpolasi ke script.
/// `serde_json` menulis string dengan escape yang sama untuk input umum
/// (quote, backslash, control char); U+2028/U+2029 dibiarkan mentah oleh
/// `JSON.stringify` maupun `serde_json`.
fn q(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

/// `PAGE_STATE` asal — snapshot kesiapan halaman yang di-evaluate berulang
/// sampai `state.ready` atau deadline (di executor asal).
pub const PAGE_STATE: fn() -> String = || {
    format!(
        "(() => {{\n  const body = document.body ? document.body.innerText : '';\n  const hydration = document.querySelector('[data-hatch-shell-hydration-state]');\n  return {{\n    ready: document.readyState === 'complete' && !!document.querySelector({})\n           && (!hydration || hydration.getAttribute('data-hatch-shell-hydration-state') === 'hydrated')\n           && !body.includes('Connecting...'),\n    hasInput: !!document.querySelector({}),\n    path: location.pathname,\n    head: body.slice(0, 800),\n  }};\n}})()",
        q(INPUT),
        q(INPUT)
    )
};

/// `CHAT_STATE` asal — snapshot percakapan untuk deteksi output baru setelah
/// mengirim prompt.
pub const CHAT_STATE: fn() -> String = || {
    format!(
        "(() => {{\n  const scrollers = [...document.querySelectorAll('*')].filter(e => {{\n    const s = getComputedStyle(e);\n    return (s.overflowY === 'auto' || s.overflowY === 'scroll') && e.scrollHeight > e.clientHeight + 50;\n  }});\n  scrollers.forEach(e => {{ e.scrollTop = e.scrollHeight; }});\n  const bubbles = [...document.querySelectorAll({ag})];\n  const last = bubbles.length ? (bubbles[bubbles.length - 1].innerText || '').trim() : '';\n  const atts = [...document.querySelectorAll({at})].map(a => {{\n    const v = a.querySelector('video'), i = a.querySelector('img');\n    const m = v || i;\n    return {{\n      tid: a.getAttribute('data-testid') || '',\n      kind: v ? 'video' : (i ? 'image' : 'unknown'),\n      src: m ? (m.currentSrc || m.src || '') : '',\n      w: m ? (m.videoWidth || m.naturalWidth || 0) : 0,\n      h: m ? (m.videoHeight || m.naturalHeight || 0) : 0,\n    }};\n  }});\n  const tail = document.body ? document.body.innerText.slice(-600) : '';\n  return {{ agentCount: bubbles.length, lastText: last,\n            generating: !!document.querySelector({sb}),\n            approval: !!document.querySelector({ac}),\n            attachments: atts, tail }};\n}})()",
        ag = q(AGENT_BUBBLE),
        at = q(ATTACHMENT),
        sb = q(STOP_BUTTON),
        ac = q(APPROVAL_CARD),
    )
};

/// `DENY_APPROVALS` asal — klik "Deny" di semua approval card yang pending.
pub const DENY_APPROVALS: fn() -> String = || {
    format!(
        "(() => {{\n  const denied = [];\n  for (const card of document.querySelectorAll({})) {{\n    const btn = [...card.querySelectorAll('button,[role=button]')]\n      .find(b => /^(deny|decline|reject|don.t allow)$/i.test((b.innerText || '').trim()));\n    if (btn && !btn.disabled) {{\n      btn.click();\n      denied.push(card.getAttribute('aria-label') || 'approval request');\n    }}\n  }}\n  return denied;\n}})()",
        q(APPROVAL_CARD)
    )
};

/// `LAST_BUBBLE_MEDIA` asal — probe media di bubble terakhir bila attachment
/// inline tak kunjung muncul.
pub const LAST_BUBBLE_MEDIA: fn() -> String = || {
    format!(
        "(() => {{\n  const bubbles = [...document.querySelectorAll({ag})];\n  const b = bubbles.length ? bubbles[bubbles.length - 1] : null;\n  if (!b) return {{ links: [], html: '' }};\n  const urls = [];\n  const push = (u) => {{ if (u && !urls.includes(u)) urls.push(u); }};\n  b.querySelectorAll('video, source').forEach(m => push(m.currentSrc || m.src || ''));\n  b.querySelectorAll('a[href]').forEach(a => push(a.href || ''));\n  b.querySelectorAll('img').forEach(m => push(m.currentSrc || m.src || ''));\n  const text = b.innerText || '';\n  const re = /https?:\\/\\/[^\\s)<>\"']+/g;\n  let mm; while ((mm = re.exec(text))) push(mm[0]);\n  return {{ links: urls, html: (b.outerHTML || '').slice(0, 2000) }};\n}})()",
        ag = q(AGENT_BUBBLE)
    )
};

/// `fillInputScript(text)` asal — set nilai textarea lewat native setter
/// supaya React menangkapnya.
pub fn fill_input_script(text: &str) -> String {
    format!(
        "(() => {{\n  const ta = document.querySelector({});\n  if (!ta) return {{ ok: false, err: 'no-input' }};\n  ta.focus();\n  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;\n  setter.call(ta, {});\n  ta.dispatchEvent(new Event('input', {{ bubbles: true }}));\n  return {{ ok: true, len: ta.value.length }};\n}})()",
        q(INPUT),
        q(text)
    )
}

/// `CLICK_SEND` asal — klik tombol send yang terlihat.
pub const CLICK_SEND: fn() -> String = || {
    "(() => {\n  const btn = [...document.querySelectorAll('button,[role=button]')]\n    .filter(b => b.offsetParent !== null)\n    .find(b => /send|发送/i.test((b.getAttribute('aria-label') || '') + ' ' + (b.getAttribute('data-testid') || '')));\n  if (!btn) return 'missing';\n  if (btn.disabled) return 'disabled';\n  btn.click();\n  return 'clicked';\n})()"
        .to_string()
};

/// `INPUT_EMPTY` asal.
pub const INPUT_EMPTY: fn() -> String = || {
    format!("!(document.querySelector({}) || {{ value: '' }}).value", q(INPUT))
};

/// `SUBMIT_ENTER` (tambahan port) — fallback Enter sintetis bila tombol
/// send tak ditemukan. Asal memakai `page.keyboard.press("Enter")`
/// (trusted input); seam pool tidak mengekspos `Input.dispatchKeyEvent`,
/// jadi event keyboard sintetis di-dispatch ke textarea — handler yang
/// memeriksa `isTrusted` bisa mengabaikannya.
pub const SUBMIT_ENTER: fn() -> String = || {
    format!(
        "(() => {{\n  const ta = document.querySelector({});\n  if (!ta) return false;\n  ta.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true, cancelable: true }}));\n  return true;\n}})()",
        q(INPUT)
    )
};

/// Sumber fungsi `evaluate_with_arg` untuk re-seed cookie hasil rotasi:
/// `(cookies) => ...` menugaskan `document.cookie` per string assignment
/// yang dibangun [`cookie_assignment`].
pub const SEED_COOKIES_FN: &str =
    "(cookies) => { for (const c of cookies) document.cookie = c; return cookies.length; }";

/// Satu string assignment `document.cookie` untuk pasangan cookie;
/// flag-nya mencerminkan `session::to_muse_cookies`: host-only untuk
/// `__Host-`, sisanya `.muse.ai`; Path=/, Secure, SameSite=Lax.
pub fn cookie_assignment(name: &str, value: &str) -> String {
    let domain = if name.starts_with("__Host-") {
        "muse.ai"
    } else {
        ".muse.ai"
    };
    format!("{name}={value}; Path=/; Domain={domain}; Secure; SameSite=Lax")
}

/// `attachFileScript(b64, mime, filename)` asal — tempel file ke file input
/// halaman lewat DataTransfer.
pub fn attach_file_script(b64: &str, mime: &str, filename: &str) -> String {
    format!(
        "(() => {{\n  try {{\n    const input = document.querySelector({});\n    if (!input) return {{ ok: false, err: 'no-file-input' }};\n    const bin = atob({});\n    const bytes = new Uint8Array(bin.length);\n    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);\n    const dt = new DataTransfer();\n    dt.items.add(new File([bytes], {}, {{ type: {} }}));\n    input.files = dt.files;\n    input.dispatchEvent(new Event('change', {{ bubbles: true }}));\n    return {{ ok: true }};\n  }} catch (e) {{ return {{ ok: false, err: String(e) }}; }}\n}})()",
        q(FILE_INPUT),
        q(b64),
        q(filename),
        q(mime)
    )
}

/// `fetchAsBase64Script(url)` asal — fetch URL (termasuk `blob:`) di konteks
/// halaman, kembalikan base64.
pub fn fetch_as_base64_script(url: &str) -> String {
    format!(
        "(async () => {{\n  try {{\n    const r = await fetch({});\n    const b = await r.blob();\n    const buf = new Uint8Array(await b.arrayBuffer());\n    let s = '';\n    for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode.apply(null, buf.subarray(i, i + 0x8000));\n    return {{ ok: true, mime: b.type || '', b64: btoa(s) }};\n  }} catch (e) {{ return {{ ok: false, err: String(e) }}; }}\n}})()",
        q(url)
    )
}

pub fn module_name() -> &'static str {
    "open-sse/executors/muse-web/dom.js"
}
