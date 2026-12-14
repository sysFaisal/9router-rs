//! port dari 9router `open-sse/rtk/filters/goTest.js`.
//! go test -json: keep the summary and every output line of a failed test
//! verbatim. Upstream keeps at most 5 lines per failure and truncates them;
//! this port never truncates failure output.

#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::Value;

/// `goTest.filterName` asal.
pub const FILTER_NAME: &str = "go-test";

// test2json may prefix the first record with a UTF-8 BOM.
const BOM: char = '\u{feff}';

fn isTestAction(action: &str) -> bool {
    matches!(
        action,
        "run" | "pause" | "cont" | "pass" | "bench" | "fail" | "output" | "skip" | "start" | "build-output" | "build-fail"
    )
}

fn parseEvent(line: &str) -> Option<Value> {
    // test2json may prefix the first record with a UTF-8 BOM.
    let trimmed = line.trim().strip_prefix(BOM).map(str::trim_start).unwrap_or(line.trim());
    let trimmed = trimmed.strip_prefix(BOM).unwrap_or(trimmed);
    if !trimmed.starts_with('{') {
        return None;
    }
    let event: Value = serde_json::from_str(trimmed).ok()?;
    if !event.is_object() {
        return None;
    }
    if event.get("Action").and_then(Value::as_str).is_none() {
        return None;
    }
    Some(event)
}

fn evStr<'a>(event: &'a Value, field: &str) -> Option<&'a str> {
    event.get(field).and_then(Value::as_str)
}

fn evHas(event: &Value, field: &str) -> bool {
    event.get(field).is_some_and(|v| !v.is_null())
}

/// Only a leading go test stream counts; JSON quoted inside other text does not.
pub fn isGoTestJson(text: &str) -> bool {
    for raw in text.split('\n') {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("go: downloading ") {
            continue;
        }

        let Some(event) = parseEvent(trimmed) else { return false };
        let action = evStr(&event, "Action").unwrap_or("");
        if !isTestAction(action) {
            return false;
        }
        if evHas(&event, "Package") || evHas(&event, "Test") || event.get("Output").is_some() || event.get("Elapsed").is_some() {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct Pkg {
    pass: usize,
    fail: usize,
    skip: usize,
    failed_tests: Vec<String>,
    package_output: Vec<String>,
    build_errors: Vec<String>,
    build_failed: bool,
    build_import: Option<String>,
    package_failed: bool,
}

pub fn goTest(input: &str) -> String {
    if !isGoTestJson(input) {
        return input.to_string();
    }

    let mut packages: BTreeMap<String, Pkg> = BTreeMap::new();
    let mut build_by_import: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut outputs_by_test: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut residual: Vec<String> = Vec::new();

    for raw in input.split('\n') {
        let event = parseEvent(raw);
        let Some(event) = event.filter(|e| isTestAction(evStr(e, "Action").unwrap_or(""))) else {
            if !raw.trim().is_empty() {
                residual.push(raw.to_string());
            }
            continue;
        };

        let action = evStr(&event, "Action").unwrap_or("").to_string();

        if action == "build-output" {
            if let (Some(import_path), Some(output)) = (evStr(&event, "ImportPath"), evStr(&event, "Output")) {
                build_by_import
                    .entry(import_path.to_string())
                    .or_default()
                    .push(output.trim_end().to_string());
            }
            continue;
        }
        if action == "build-fail" {
            continue;
        }

        let pkg_name = evStr(&event, "Package").unwrap_or("unknown").to_string();
        let pkg = packages.entry(if pkg_name.is_empty() { "unknown".to_string() } else { pkg_name.clone() }).or_default();

        if action == "output" {
            let Some(output) = evStr(&event, "Output") else { continue };
            if let Some(test) = evStr(&event, "Test") {
                let key = format!("{}\0{}", evStr(&event, "Package").unwrap_or("unknown"), test);
                outputs_by_test.entry(key).or_default().push(output.trim_end().to_string());
            } else if !output.trim().is_empty() {
                pkg.package_output.push(output.trim_end().to_string());
            }
            continue;
        }

        if action == "pass" && evHas(&event, "Test") {
            if evStr(&event, "Test").is_some_and(|t| !t.is_empty()) {
                pkg.pass += 1;
                continue;
            }
        }
        if action == "skip" && evHas(&event, "Test") {
            if evStr(&event, "Test").is_some_and(|t| !t.is_empty()) {
                pkg.skip += 1;
                continue;
            }
        }
        if action != "fail" {
            continue;
        }

        if let Some(test) = evStr(&event, "Test").filter(|t| !t.is_empty()) {
            pkg.fail += 1;
            pkg.failed_tests.push(test.to_string());
        } else if let Some(failed_build) = evStr(&event, "FailedBuild") {
            pkg.build_failed = true;
            pkg.build_import = Some(failed_build.to_string());
        } else {
            pkg.package_failed = true;
        }
    }

    let mut total_pass: usize = 0;
    let mut total_fail: usize = 0;
    let mut total_skip: usize = 0;
    let mut total_build_fail: usize = 0;
    let mut total_pkg_fail: usize = 0;
    for (_name, pkg) in packages.iter_mut() {
        total_pass += pkg.pass;
        total_fail += pkg.fail;
        total_skip += pkg.skip;
        if pkg.build_failed {
            if let Some(imp) = &pkg.build_import {
                pkg.build_errors = build_by_import.get(imp).cloned().unwrap_or_default();
            }
            total_build_fail += 1;
        }
        // A package-level fail after a test failure is just test2json's cascade.
        if pkg.package_failed && pkg.fail == 0 && !pkg.build_failed {
            total_pkg_fail += 1;
        }
    }

    // Nothing to summarise: keep the stream untouched rather than replace it.
    if total_pass == 0 && total_fail == 0 && total_build_fail == 0 && total_pkg_fail == 0 {
        return input.to_string();
    }

    let mut out: Vec<String> = Vec::new();
    let mut header = format!(
        "Go test: {} passed, {} failed",
        total_pass,
        total_fail + total_build_fail + total_pkg_fail
    );
    if total_skip > 0 {
        header += &format!(", {} skipped", total_skip);
    }
    out.push(format!("{} in {} packages", header, packages.len()));

    for (name, pkg) in &packages {
        if !pkg.package_failed || pkg.fail > 0 || pkg.build_failed {
            continue;
        }
        out.push(format!("\n{} [FAIL]", compactPackage(name)));
        for line in &pkg.package_output {
            out.push(format!("  {}", line.trim()));
        }
    }

    for (name, pkg) in &packages {
        if !pkg.build_failed {
            continue;
        }
        out.push(format!("\n{} [build failed]", compactPackage(name)));
        for line in &pkg.build_errors {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                out.push(format!("  {}", trimmed));
            }
        }
    }

    for (name, pkg) in &packages {
        if pkg.fail == 0 {
            continue;
        }
        out.push(format!("\n{} ({} passed, {} failed)", compactPackage(name), pkg.pass, pkg.fail));
        for test in &pkg.failed_tests {
            out.push(format!("  [FAIL] {}", test));
            let key = format!("{}\0{}", name, test);
            if let Some(lines) = outputs_by_test.get(&key) {
                for line in lines {
                    out.push(format!("     {}", line.trim()));
                }
            }
        }
    }

    let residual_text = residual.join("\n").trim_end_matches('\n').to_string();
    if !residual_text.trim().is_empty() {
        out.push(format!("\n{}", residual_text));
    }

    out.join("\n").trim_end_matches('\n').to_string()
}

fn compactPackage(name: &str) -> &str {
    if name.is_empty() {
        return "unknown";
    }
    match name.rfind('/') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(action: &str, extra: &str) -> String {
        format!("{{\"Action\":\"{}\"{}}}", action, extra)
    }

    #[test]
    fn detects_go_test_json_head() {
        let input = ev("run", ",\"Package\":\"example.com/p\",\"Test\":\"TestA\"");
        assert!(isGoTestJson(&input));
        assert!(!isGoTestJson("not json at all"));
        assert!(!isGoTestJson(""));
    }

    #[test]
    fn summarizes_pass_and_fail_with_output() {
        let input = [
            ev("run", ",\"Package\":\"example.com/p\",\"Test\":\"TestOk\""),
            ev("pass", ",\"Package\":\"example.com/p\",\"Test\":\"TestOk\",\"Elapsed\":0.1"),
            ev("run", ",\"Package\":\"example.com/p\",\"Test\":\"TestBad\""),
            "{\"Action\":\"output\",\"Package\":\"example.com/p\",\"Test\":\"TestBad\",\"Output\":\"expected 1 got 2\\n\"}".to_string(),
            ev("fail", ",\"Package\":\"example.com/p\",\"Test\":\"TestBad\",\"Elapsed\":0.2"),
        ]
        .join("\n");
        let out = goTest(&input);
        assert!(out.starts_with("Go test: 1 passed, 1 failed in 1 packages"), "{}", out);
        assert!(out.contains("  [FAIL] TestBad"), "{}", out);
        assert!(out.contains("     expected 1 got 2"), "{}", out);
    }

    #[test]
    fn non_go_input_passthrough() {
        assert_eq!(goTest("plain output\nmore"), "plain output\nmore");
    }
}
