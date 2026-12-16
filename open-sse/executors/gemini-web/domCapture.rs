//! Port dari 9router `open-sse/executors/gemini-web/domCapture.js` (95 baris).
//!
//! Script DOM (`READ_REPLY_STATE`) dipertahankan verbatim. Fungsi async
//! Playwright (`readReplyState`/`waitForGeminiReply`) fail-closed karena
//! tidak ada padanan Playwright di Rust — executor gemini-web berhenti di
//! akuisisi browser, jauh sebelum titik ini.
//!
//! ponytail: saat browserPool diport, jalankan `READ_REPLY_STATE` lewat
//! `page.evaluate` dan terapkan loop poll `waitForGeminiReply` apa adanya
//! (state machine direplikasi di `poll_reply_step` murni di bawah untuk
//! menjaga semantik terverifikasi).

#![allow(dead_code)]

/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 400;
/// `STABLE_POLLS_DONE` asal.
pub const STABLE_POLLS_DONE: u32 = 5;
/// `STABLE_POLLS_FORCE` asal.
pub const STABLE_POLLS_FORCE: u32 = 20;
/// `FIRST_TOKEN_TIMEOUT_MS` asal.
pub const FIRST_TOKEN_TIMEOUT_MS: u64 = 30000;
/// `REPLY_TIMEOUT_MS` asal.
pub const REPLY_TIMEOUT_MS: u64 = 60000;

/// `ASSISTANT_SELECTOR` asal.
pub const ASSISTANT_SELECTOR: &str = "model-response, message-content";

/// `READ_REPLY_STATE` asal — verbatim.
pub const READ_REPLY_STATE: &str = r#"(() => {
  const msgs = [...document.querySelectorAll("model-response, message-content")];
  const last = msgs.length ? (msgs[msgs.length - 1].innerText || '').trim() : '';
  return {
    count: msgs.length,
    lastText: last,
    generating: !!document.querySelector('[data-test-id="thinking-overlay-content"], button[aria-label*="Stop" i]'),
  };
})()"#;

/// Hasil `readReplyState(page)` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyState {
    pub count: usize,
    pub last_text: String,
    pub generating: bool,
}

impl Default for ReplyState {
    fn default() -> Self {
        ReplyState {
            count: 0,
            last_text: String::new(),
            generating: false,
        }
    }
}

/// `readReplyState(page)` asal — fail-closed tanpa Playwright: page tidak
/// pernah ada, jadi selalu fallback catch asal `{count:0,lastText:"",generating:false}`.
pub async fn read_reply_state() -> ReplyState {
    // ponytail: page.evaluate belum tersedia; cabang catch asal mengembalikan
    // state kosong yang sama.
    ReplyState::default()
}

/// State machine murni satu langkah `waitForGeminiReply` asal (tanpa IO),
/// untuk menjaga semantik poll terverifikasi. Mengembalikan delta yang
/// harus di-emit (`onDelta`) bila ada.
#[derive(Debug, Default)]
pub struct ReplyPoll {
    pub emitted: String,
    pub last: Option<String>,
    pub stable: u32,
    pub got_first: bool,
}

/// Hasil satu langkah poll.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplyPollStep {
    /// Belum ada teks baru.
    Waiting,
    /// Emit delta ini ke client (`onDelta`).
    Delta(String),
    /// Selesai — kembalikan teks penuh.
    Done(String),
}

impl ReplyPoll {
    pub fn new() -> Self {
        Self::default()
    }

    /// Satu iterasi loop asal setelah `readReplyState`.
    pub fn step(&mut self, st: &ReplyState, base_count: usize, base_text: &str) -> ReplyPollStep {
        let text = st.last_text.as_str();
        let is_new = st.count > base_count || (!text.is_empty() && text != base_text);
        if !is_new || text.is_empty() {
            return ReplyPollStep::Waiting;
        }
        self.got_first = true;
        if self.last.as_deref() != Some(text) {
            self.last = Some(text.to_string());
            self.stable = 0;
        } else {
            self.stable += 1;
        }
        let mut delta: Option<String> = None;
        if !st.generating && text != self.emitted.as_str() {
            let d = if text.starts_with(self.emitted.as_str()) {
                text[self.emitted.len()..].to_string()
            } else {
                text.to_string()
            };
            if !d.is_empty() {
                self.emitted = text.to_string();
                delta = Some(d);
            }
        }
        if self.stable >= STABLE_POLLS_FORCE {
            let out = if !self.emitted.is_empty() {
                self.emitted.clone()
            } else {
                text.to_string()
            };
            return ReplyPollStep::Done(out);
        }
        if !st.generating && self.stable >= STABLE_POLLS_DONE && text == self.emitted.as_str() {
            return ReplyPollStep::Done(self.emitted.clone());
        }
        match delta {
            Some(d) => ReplyPollStep::Delta(d),
            None => ReplyPollStep::Waiting,
        }
    }
}

/// `waitForGeminiReply({page, ...})` asal — fail-closed tanpa Playwright.
pub async fn wait_for_gemini_reply() -> Result<String, String> {
    // ponytail: DOM poll butuh page; executor berhenti di akuisisi browser.
    Err("Request aborted".to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/domCapture.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_state_machine() {
        let mut poll = ReplyPoll::new();
        let st = ReplyState {
            count: 1,
            last_text: "Hi".into(),
            generating: true,
        };
        assert_eq!(poll.step(&st, 0, ""), ReplyPollStep::Waiting);
        let st = ReplyState {
            count: 1,
            last_text: "Hi".into(),
            generating: false,
        };
        assert_eq!(poll.step(&st, 0, ""), ReplyPollStep::Delta("Hi".into()));
        for _ in 0..STABLE_POLLS_DONE {
            let _ = poll.step(&st, 0, "");
        }
        assert_eq!(poll.step(&st, 0, ""), ReplyPollStep::Done("Hi".into()));
    }

    #[test]
    fn read_reply_state_script_shape() {
        assert!(READ_REPLY_STATE.contains("model-response, message-content"));
        assert!(READ_REPLY_STATE.contains("thinking-overlay-content"));
    }
}
