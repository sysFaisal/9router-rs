//! Port 1:1 dari 9router `src/lib/pxpipe/service.js` (49 baris).
//!
//! Mapping nama: `getPxpipeStatus -> get_pxpipe_status`,
//! `runHealthCheck -> run_health_check`.
//! Agregasi status persis asal; mode selalu "library".

use serde_json::{json, Value};

/// Aggregate status for the Token Saver card and /api/pxpipe/status.
/// "running" in library mode = module loaded into this process.
pub fn get_pxpipe_status() -> Value {
    let install = crate::stub_lib_pxpipe_install::get_install_info();
    let loaded = crate::stub_lib_pxpipe_loader::get_loaded_info();
    json!({
        "installed": install.installed,
        "installing": crate::stub_lib_pxpipe_install::is_installing(),
        "version": install.version,
        "path": install.path,
        "running": loaded.loaded,
        "loadedAt": loaded.loaded_at,
        "uptimeMs": if loaded.loaded {
            loaded.loaded_at.map(|t| now_ms() - t).unwrap_or(0)
        } else {
            0
        },
        "npmAvailable": crate::stub_lib_pxpipe_install::find_npm().is_some(),
        "mode": "library",
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// PRD health checklist, adapted to library mode: installed? → module loads
// (the "executable found / port listening" equivalent) → test request transforms.
pub async fn run_health_check() -> Value {
    let mut checks: Vec<Value> = Vec::new();

    let install = crate::stub_lib_pxpipe_install::get_install_info();
    checks.push(json!({
        "id": "installed",
        "label": "PXPIPE installed",
        "ok": install.installed,
        "detail": install.version.as_ref().map(|v| format!("v{v}")),
    }));
    if !install.installed {
        return json!({"healthy": false, "checks": checks, "error": "pxpipe not installed"});
    }

    match crate::stub_lib_pxpipe_loader::load_pxpipe().await {
        Ok(_) => {
            checks.push(json!({
                "id": "module",
                "label": "Transform module loads",
                "ok": true,
                "detail": install.version.as_ref().map(|v| format!("v{v}")),
            }));
        }
        Err(e) => {
            checks.push(json!({
                "id": "module",
                "label": "Transform module loads",
                "ok": false,
                "detail": e,
            }));
            return json!({
                "healthy": false,
                "checks": checks,
                "error": format!("Cannot load module: {e}"),
            });
        }
    }

    match crate::stub_lib_pxpipe_loader::self_test().await {
        Ok(test) => {
            let duration = test.get("durationMs").and_then(Value::as_i64).unwrap_or(0);
            let reason = test.get("reason").and_then(Value::as_str).unwrap_or("");
            checks.push(json!({
                "id": "transform",
                "label": "Test request transforms",
                "ok": true,
                "detail": format!("{duration}ms ({reason})"),
            }));
        }
        Err(e) => {
            checks.push(json!({
                "id": "transform",
                "label": "Test request transforms",
                "ok": false,
                "detail": e,
            }));
            return json!({
                "healthy": false,
                "checks": checks,
                "error": format!("Self-test failed: {e}"),
            });
        }
    }

    json!({"healthy": true, "checks": checks, "error": Value::Null})
}

pub fn module_name() -> &'static str {
    "src/lib/pxpipe/service.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_shape() {
        let s = get_pxpipe_status();
        assert_eq!(s["mode"], "library");
        assert!(s.get("installed").is_some());
        assert!(s.get("npmAvailable").is_some());
    }

    #[tokio::test]
    async fn health_check_first_gate_shape() {
        let h = run_health_check().await;
        assert!(h.get("healthy").is_some());
        let checks = h["checks"].as_array().unwrap();
        assert!(!checks.is_empty());
        assert_eq!(checks[0]["id"], "installed");
    }
}
