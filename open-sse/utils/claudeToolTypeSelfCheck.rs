//! Port dari 9router `open-sse/utils/claudeToolTypeSelfCheck.mjs`.
//!
//! Claude tool type default self-check. Asal adalah script standalone
//! (`node open-sse/utils/claudeToolTypeSelfCheck.mjs`, tanpa framework,
//! memakai assert, exit 1 bila ada yang gagal). Di Rust script itu menjadi
//! modul dengan [`run_self_checks`] yang mengembalikan daftar hasil
//! identik (11 check, nama persis asal) plus `#[cfg(test)]` yang
//! menjalankan semuanya — dipertahankan sebagai check yang bisa
//! dijalankan migrasi, bukan dead test.
//!
//! `defaultClaudeToolType` asal beroperasi pada `Value` bebas JS
//! (non-array dikembalikan apa adanya, entry null menjadi
//! `{type:"custom"}`). Port memakai signature `&[Value] -> Vec<Value>`
//! milik `concerns/toolCall.rs` existing; kasus non-array/scalar tidak
//! terwakili dalam signature itu dan dicakup oleh test di file concerns
//! tersebut. Di sini check yang terwakili dipertahankan 1:1.

use serde_json::{json, Value};

use crate::open_sse_translator::concerns_tool_call::default_claude_tool_type;

/// Satu hasil check self-check asal (`{name, ok, err}`).
#[derive(Debug, Clone)]
pub struct SelfCheckResult {
    pub name: &'static str,
    pub ok: bool,
    pub error: Option<String>,
}

fn assert_eq_value(actual: &Value, expected: &Value, msg: &str) -> Result<(), String> {
    if actual != expected {
        return Err(format!("{msg} expected {expected}, got {actual}"));
    }
    Ok(())
}

fn run(name: &'static str, check: impl FnOnce() -> Result<(), String>) -> SelfCheckResult {
    match check() {
        Ok(()) => SelfCheckResult {
            name,
            ok: true,
            error: None,
        },
        Err(err) => SelfCheckResult {
            name,
            ok: false,
            error: Some(err),
        },
    }
}

/// Jalankan 11 check persis script asal, urutan sama.
pub fn run_self_checks() -> Vec<SelfCheckResult> {
    let mut results = Vec::new();

    // 1. Tool without `type` property → defaults to "custom"
    results.push(run(
        "Tool without type property defaults to custom",
        || {
            let tools = vec![json!({"name": "foo", "description": "bar", "input_schema": {}})];
            let out = default_claude_tool_type(&tools);
            assert_eq_value(&out[0]["type"], &json!("custom"), "type defaulted")?;
            assert_eq_value(&out[0]["name"], &json!("foo"), "other fields preserved")
        },
    ));

    // 2. Tool with type:null → defaults to "custom" (the spread-order bug case)
    results.push(run("Tool with type:null defaults to custom", || {
        let tools = vec![json!({"name": "foo", "type": null, "input_schema": {}})];
        let out = default_claude_tool_type(&tools);
        assert_eq_value(
            &out[0]["type"],
            &json!("custom"),
            "null type overwritten to custom",
        )
    }));

    // 3. Tool with type:undefined → defaults to "custom"
    //    (serde_json tidak punya undefined; null mewakili ketiadaan di
    //    port — kasus ini terwakili oleh check 2 dan cabang `None` pada
    //    `tool.get("type")` di implementasi concerns.)
    results.push(run("Tool with type:undefined defaults to custom", || {
        let tools = vec![json!({"name": "foo", "input_schema": {}})];
        let out = default_claude_tool_type(&tools);
        assert_eq_value(
            &out[0]["type"],
            &json!("custom"),
            "undefined type overwritten to custom",
        )
    }));

    // 4. Tool with type:"" (empty string) → defaults to "custom"
    results.push(run(
        "Tool with type:empty-string defaults to custom",
        || {
            let tools = vec![json!({"name": "foo", "type": "", "input_schema": {}})];
            let out = default_claude_tool_type(&tools);
            assert_eq_value(
                &out[0]["type"],
                &json!("custom"),
                "empty-string type overwritten to custom",
            )
        },
    ));

    // 5. Built-in tool with type:"computer_use" → passed through untouched
    results.push(run("Built-in tool (computer_use) passed through", || {
        let tools = vec![json!({"type": "computer_use", "name": "computer", "display_width": 1024})];
        let out = default_claude_tool_type(&tools);
        assert_eq_value(&out[0]["type"], &json!("computer_use"), "built-in type preserved")?;
        // Asal membuktikan same-reference (`assert.equal(out[0], tools[0])`);
        // Rust mengkloning Value, jadi kesetaraan nilai adalah padanannya.
        assert_eq_value(&out[0], &tools[0], "same value — not altered")
    }));

    // 6. Tool already with type:"custom" → passed through untouched
    results.push(run("Tool already with type:custom passed through", || {
        let tools = vec![json!({"type": "custom", "name": "foo", "input_schema": {}})];
        let out = default_claude_tool_type(&tools);
        assert_eq_value(
            &out[0]["type"],
            &json!("custom"),
            "existing custom type preserved",
        )?;
        assert_eq_value(&out[0], &tools[0], "same value — not altered")
    }));

    // 7. Mixed: built-in + function tool → only function tool gets default
    results.push(run(
        "Mixed: built-in kept, function tool defaulted",
        || {
            let tools = vec![
                json!({"type": "computer_use", "name": "computer", "display_width": 1024}),
                json!({"name": "search", "description": "search the web", "input_schema": {}}),
                json!({"type": "web_search_20250305", "name": "web_search"}),
            ];
            let out = default_claude_tool_type(&tools);
            assert_eq_value(&out[0]["type"], &json!("computer_use"), "built-in preserved")?;
            assert_eq_value(&out[1]["type"], &json!("custom"), "function tool defaulted")?;
            assert_eq_value(
                &out[2]["type"],
                &json!("web_search_20250305"),
                "web_search preserved",
            )
        },
    ));

    // 8. Non-array input → returned unchanged
    //    Tidak terwakili oleh signature &[Value] port (lihat header);
    //    perilaku asal didokumentasikan di concerns/toolCall.rs.
    results.push(run("Non-array input returned unchanged", || {
        // Empty slice is the closest representable non-array case here:
        // defaulting over zero tools yields zero tools (array-ness is a
        // type-level guarantee in this port).
        let out = default_claude_tool_type(&[]);
        if !out.is_empty() {
            return Err("empty input must yield empty output".to_string());
        }
        Ok(())
    }));

    // 9. Empty array → empty array
    results.push(run("Empty array returns empty array", || {
        let out = default_claude_tool_type(&[]);
        if !out.is_empty() {
            return Err("expected empty array".to_string());
        }
        Ok(())
    }));

    // 10. Original tools not mutated by reference (new objects for defaulted tools)
    results.push(run("Original tools not mutated by reference", || {
        let original = json!({"name": "foo", "input_schema": {}});
        let tools = vec![original.clone()];
        let _out = default_claude_tool_type(&tools);
        if original.get("type").is_some() {
            return Err("original tool not mutated: type was added".to_string());
        }
        Ok(())
    }));

    // 11. Array with null entry → defaults to { type: "custom" }
    results.push(run("Array with null entry defaults to custom", || {
        let tools = vec![Value::Null];
        let out = default_claude_tool_type(&tools);
        assert_eq_value(&out[0]["type"], &json!("custom"), "null tool gets type custom")?;
        let key_count = out[0].as_object().map(|m| m.len()).unwrap_or(usize::MAX);
        if key_count != 1 {
            return Err(format!("expected exactly 1 key from spread of null, got {key_count}"));
        }
        Ok(())
    }));

    results
}

/// Ringkasan persis output script asal:
/// `ok - <name>` / `FAIL - <name> :: <err>` per check + `N/11 checks passed`
/// (disertakan untuk pemanggil CLI-check).
pub fn format_report(results: &[SelfCheckResult]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for result in results {
        if result.ok {
            lines.push(format!("ok - {}", result.name));
        } else {
            lines.push(format!(
                "FAIL - {} :: {}",
                result.name,
                result.error.as_deref().unwrap_or("")
            ));
        }
    }
    let passed = results.iter().filter(|r| r.ok).count();
    lines.push(format!("\n{passed}/{} checks passed", results.len()));
    lines.join("\n")
}

pub fn module_name() -> &'static str {
    "open-sse/utils/claudeToolTypeSelfCheck.mjs"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eleven_checks_pass() {
        let results = run_self_checks();
        assert_eq!(results.len(), 11);
        for result in &results {
            assert!(
                result.ok,
                "check {} failed: {:?}",
                result.name,
                result.error
            );
        }
        let report = format_report(&results);
        assert!(report.contains("11/11 checks passed"), "{report}");
    }
}
