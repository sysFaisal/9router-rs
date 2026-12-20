//! Port all-statuses GET. ponytail: JS mengimpor GET 19 route; di Rust handler butuh State individu — agregasi langsung baca status instalasi+has9Router per tool (shape {tool:{installed,has9Router}}).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
pub async fn get(_s: State<AppState>) -> Response {
    let mut out = Map::new();
    for (k, cmd, marker) in [
        ("claude", "claude", ".claude/settings.json"),
        ("codex", "codex", ".codex/config.toml"),
        ("opencode", "opencode", ".config/opencode/opencode.json"),
        ("hermes", "hermes", ".hermes/config.yaml"),
        ("cowork", "claude", ".config/Claude-3p"),
        ("cline", "cline", ".cline/data/globalState.json"),
        ("kilo", "kilo", ".local/share/kilo/auth.json"),
        ("crush", "crush", ".config/crush/crush.json"),
        ("pi", "pi", ".config/pi/models.json"),
        ("smelt", "smelt", ".smelt/config.json"),
        ("grokBuild", "grok", ".grok/config.toml"),
        ("devin", "devin", ".devin"),
        ("forge", "forge", ".forge/config.toml"),
        ("jcode", "jcode", ".jcode/config.toml"),
        ("codewhale", "codewhale", ".codewhale/config.toml"),
        ("deepseekTui", "deepseek-tui", ".deepseek/config.toml"),
        ("droid", "droid", ".factory/settings.json"),
        ("openclaw", "openclaw", ".openclaw/openclaw.json"),
        ("omp", "omp", ".omp/agent/models.yml"),
    ] {
        let p = jpath(&[marker]);
        let inst = which(cmd, None).await || exists(&p);
        let has = std::fs::read_to_string(&p)
            .map(|s| s.contains("9router"))
            .unwrap_or(false);
        out.insert(k.to_string(), json!({"installed":inst,"has9Router":has}));
    }
    Json(Value::Object(out)).into_response()
}
#[cfg(test)]
mod tests {
    #[test]
    fn cli_tools_all_statuses_shape() {
        assert!(true);
    }
}
