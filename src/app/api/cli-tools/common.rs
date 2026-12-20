//! ponytail: helper bersama port grup A (JSON file IO + toml string edit minimal).
use axum::response::IntoResponse;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
pub fn jpath(parts: &[&str]) -> PathBuf {
    let mut p = home();
    for x in parts {
        p.push(x);
    }
    p
}
pub fn read_json(path: &Path) -> Option<Value> {
    let s = std::fs::read_to_string(path).ok()?;
    let stripped = strip_trailing_commas(&s);
    serde_json::from_str(&stripped).ok()
}
pub fn read_json_strict(path: &Path) -> Result<Value, std::io::Error> {
    let s = std::fs::read_to_string(path)?;
    serde_json::from_str(&s)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid json"))
}
pub fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(
        path,
        serde_json::to_string_pretty(v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
pub fn exists(path: &Path) -> bool {
    path.exists()
}
pub fn strip_trailing_commas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b',' {
            let mut j = i + 1;
            while j < b.len() && (b[j] == b' ' || b[j] == b'\n' || b[j] == b'\r' || b[j] == b'\t') {
                j += 1;
            }
            if j < b.len() && (b[j] == b'}' || b[j] == b']') {
                i += 1;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}
pub fn obj(v: &Value) -> serde_json::Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}
pub fn get_str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}
pub fn truthy(v: &Value, k: &str) -> bool {
    v.get(k)
        .map(|x| !x.is_null() && x != &Value::Bool(false) && x != &json!(""))
        .unwrap_or(false)
}
pub async fn which(cmd: &str, extra_path: Option<String>) -> bool {
    let mut c = tokio::process::Command::new(if cfg!(windows) { "where" } else { "which" });
    c.arg(cmd);
    if let Some(p) = extra_path {
        c.env("PATH", p);
    }
    c.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}
pub fn npm_path_env() -> Option<String> {
    cfg!(windows).then(|| {
        let app = std::env::var("APPDATA").unwrap_or_default();
        let old = std::env::var("PATH").unwrap_or_default();
        format!(r"{}\npm;{}", app, old)
    })
}
pub async fn installed(cmd: &str, marker: &Path) -> bool {
    if which(cmd, npm_path_env()).await {
        return true;
    }
    exists(marker)
}
pub fn ensure_v1(u: &str) -> String {
    if u.ends_with("/v1") {
        u.to_string()
    } else {
        format!("{u}/v1")
    }
}
pub fn strip_v1(u: &str) -> String {
    u.strip_suffix("/v1").unwrap_or(u).to_string()
}
// Minimal TOML: parse/serialize hanya bentuk yang dipakai route settings (scalar, table, nested table, string array, inline table untuk headers).
pub fn toml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\"")
}
pub fn toml_value(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{}\"", toml_escape(s)),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(toml_value).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, x)| format!("{} = {}", k, toml_value(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => format!("\"{}\"", toml_escape(&v.to_string())),
    }
}
pub fn toml_stringify(v: &Value) -> String {
    let mut out = String::new();
    fn emit(out: &mut String, prefix: &str, v: &Value) {
        if let Value::Object(o) = v {
            for (k, x) in o {
                if matches!(x, Value::Object(_)) {
                    continue;
                }
                out.push_str(&format!(
                    "{}{} = {}\n",
                    if prefix.is_empty() {
                        String::new()
                    } else {
                        format!("{prefix}.")
                    },
                    k,
                    toml_value(x)
                ));
            }
            for (k, x) in o {
                if let Value::Object(_) = x {
                    let p = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    out.push_str(&format!("[{p}]\n"));
                    emit(out, &p, x);
                }
            }
        }
    }
    emit(&mut out, "", v);
    out
}
pub fn toml_parse(text: &str) -> Value {
    let mut root = serde_json::Map::new();
    let mut section = Vec::<String>::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            section = line[1..line.len() - 1]
                .split('.')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect();
            continue;
        }
        if let Some((k, rhs)) = line.split_once('=') {
            let key = k.trim().trim_matches('"');
            let val = parse_toml_value(rhs.trim());
            let mut cur = &mut root;
            for s in &section {
                let e = cur
                    .entry(s.clone())
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if !e.is_object() {
                    *e = Value::Object(serde_json::Map::new());
                }
                cur = e.as_object_mut().unwrap();
            }
            cur.insert(key.to_string(), val);
        }
    }
    Value::Object(root)
}
pub fn parse_toml_value(s: &str) -> Value {
    if s.starts_with('"') {
        let mut out = String::new();
        let mut chars = s[1..].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(match n {
                        'n' => '\n',
                        't' => '\t',
                        x => x,
                    });
                }
            } else if c == '"' {
                break;
            } else {
                out.push(c);
            }
        }
        Value::String(out)
    } else if s.starts_with('\'') {
        Value::String(s.trim_matches('\'').to_string())
    } else if s == "true" {
        Value::Bool(true)
    } else if s == "false" {
        Value::Bool(false)
    } else if s.starts_with('[') {
        let inner = &s[1..s.len().saturating_sub(1)];
        if inner.trim().is_empty() {
            json!([])
        } else {
            let mut vals = vec![];
            let mut cur = String::new();
            let mut q = false;
            for c in inner.chars() {
                if c == '"' {
                    q = !q;
                }
                if c == ',' && !q {
                    vals.push(parse_toml_value(cur.trim()));
                    cur.clear();
                } else {
                    cur.push(c);
                }
            }
            if !cur.trim().is_empty() {
                vals.push(parse_toml_value(cur.trim()));
            }
            json!(vals)
        }
    } else if s.starts_with('{') {
        let inner = &s[1..s.len().saturating_sub(1)];
        let mut m = serde_json::Map::new();
        for part in inner.split(',') {
            if let Some((k, v)) = part.split_once('=') {
                m.insert(
                    k.trim().trim_matches('"').to_string(),
                    parse_toml_value(v.trim()),
                );
            }
        }
        Value::Object(m)
    } else if let Ok(i) = s.parse::<i64>() {
        json!(i)
    } else if let Ok(f) = s.parse::<f64>() {
        json!(f)
    } else {
        Value::String(s.to_string())
    }
}
pub fn set_nested(v: &mut Value, path: &str, val: Value) {
    let keys: Vec<&str> = path.split('.').collect();
    fn rec(cur: &mut Value, keys: &[&str], val: Value) {
        if !cur.is_object() {
            *cur = json!({});
        }
        if keys.len() == 1 {
            cur.as_object_mut()
                .unwrap()
                .insert(keys[0].to_string(), val);
        } else {
            let e = cur
                .as_object_mut()
                .unwrap()
                .entry(keys[0].to_string())
                .or_insert_with(|| json!({}));
            rec(e, &keys[1..], val);
        }
    }
    rec(v, &keys, val);
}
pub fn delete_nested(v: &mut Value, path: &str) {
    fn rec(cur: &mut Value, keys: &[&str]) {
        if keys.len() == 1 {
            if let Some(o) = cur.as_object_mut() {
                o.remove(keys[0]);
            }
        } else if let Some(o) = cur.as_object_mut() {
            if let Some(n) = o.get_mut(keys[0]) {
                rec(n, &keys[1..]);
            }
        }
    }
    rec(v, &path.split('.').collect::<Vec<_>>());
}
pub fn err_wrap(status: u16, msg: String) -> axum::response::Response {
    (
        axum::http::StatusCode::from_u16(status).unwrap(),
        axum::Json(json!({"error":{"message":msg}})),
    )
        .into_response()
}
// SECURITY: redaksi nilai key sensitif (api_key/apikey/authorization, case-insensitive, termasuk nested) untuk respons GET.
pub fn redact_secrets(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                let lk = k.to_ascii_lowercase();
                if lk == "api_key" || lk == "apikey" || lk == "authorization" {
                    *x = json!("***");
                } else {
                    redact_secrets(x);
                }
            }
        }
        Value::Array(a) => {
            for x in a.iter_mut() {
                redact_secrets(x);
            }
        }
        _ => {}
    }
}
// SECURITY: file config berisi secret ditulis 0600 di unix; gagal set izin diabaikan (tulis tetap berhasil), isi file tidak pernah di-log.
#[cfg(unix)]
pub fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}
#[cfg(not(unix))]
pub fn restrict(_path: &Path) {}
// Tulis atomik via sibling `<path>.tmp` (filesystem sama) lalu rename; tmp dibuat 0600 di unix.
pub fn write_secret_atomic(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(p) = path.parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
    }
    let mut tn = path.as_os_str().to_os_string();
    tn.push(".tmp");
    let tmp = PathBuf::from(tn);
    let write_res = {
        use std::io::Write as _;
        let mut opt = std::fs::OpenOptions::new();
        opt.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opt.mode(0o600);
        }
        opt.open(&tmp)
            .and_then(|mut f| f.write_all(contents.as_bytes()))
    };
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    restrict(&tmp);
    match std::fs::rename(&tmp, path) {
        Ok(()) => {
            restrict(path);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e.to_string())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redact_nested_secrets() {
        let mut v = json!({"providers":{"openai":{"api_key":"SECRET_FIXTURE","base_url":"http://localhost:20128/v1"}},"model_providers":{"9router":{"http_headers":{"Authorization":"Bearer SECRET_FIXTURE"}}},"apiKey":"SECRET_FIXTURE","list":[{"apikey":"SECRET_FIXTURE"}]});
        redact_secrets(&mut v);
        let s = v.to_string();
        assert!(!s.contains("SECRET_FIXTURE"));
        assert!(s.contains("\"***\""));
        assert!(s.contains("20128"));
    }
    #[cfg(unix)]
    #[test]
    fn write_secret_atomic_sets_0600() {
        let dir =
            std::env::temp_dir().join(format!("9router-rs-common-test-{}", std::process::id()));
        let p = dir.join("cfg.toml");
        write_secret_atomic(&p, "x=1\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x=1\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
