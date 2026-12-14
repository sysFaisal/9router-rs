//! port dari 9router `open-sse/handlers/ttsProviders/localDevice.js` — 1:1.
//!
//! ponytail:
//! - `process.platform === "win32"` JS -> `cfg!(windows)`; temp dir ->
//!   `std::env::temp_dir()` + subfolder `tts-<nanos>` (padanan `mkdtemp`).
//! - `speechSynthesis` macOS tidak tersedia di Linux sandbox: `say` gagal ->
//!   voices `[]` (fail-open persis `catch { return [] }` asal) dan synthesize
//!   error. Di macOS build, jalur sama persis asal.

#![allow(dead_code)]

use std::process::Stdio;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{base64_encode, now_ms, SynthesizeArgs, TtsError, TtsOutcome, TtsResult};

static VOICES_CACHE: Mutex<Option<Vec<Value>>> = Mutex::new(None);

async fn run_program(
    program: &str,
    args: &[&str],
    hide_window: bool,
) -> Result<std::process::Output, std::io::Error> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        let _ = hide_window;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = hide_window;
    }
    cmd.output().await
}

fn output_text(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

async fn fetch_voices_mac() -> Vec<Value> {
    let out = match run_program("say", &["-v", "?"], false).await {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let stdout = output_text(&out);
    let mut voices = Vec::new();
    for line in stdout.lines() {
        // /^([^\s].*?)\s{2,}([a-z]{2}_[A-Z]{2})/
        let Some((name, locale)) = parse_mac_line(line) else {
            continue;
        };
        let lang = locale.split('_').next().unwrap_or("");
        let country = locale.split('_').nth(1).unwrap_or("");
        voices.push(json!({
            "id": name,
            "name": name,
            "locale": locale,
            "lang": lang,
            "country": country,
            "gender": "",
        }));
    }
    voices
}

fn parse_mac_line(line: &str) -> Option<(String, String)> {
    // /^([^\s].*?)\s{2,}([a-z]{2}_[A-Z]{2})/ — nama boleh diikuti keterangan.
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 5 <= bytes.len() {
        let w = &line[i..i + 5];
        let wb = w.as_bytes();
        let is_locale = wb[0].is_ascii_lowercase()
            && wb[1].is_ascii_lowercase()
            && wb[2] == b'_'
            && wb[3].is_ascii_uppercase()
            && wb[4].is_ascii_uppercase();
        if is_locale && i >= 2 && &line[i - 2..i] == "  " {
            let name = line[..i].trim();
            if !name.is_empty() && !name.starts_with(char::is_whitespace) {
                return Some((name.to_string(), w.to_string()));
            }
        }
        i += 1;
    }
    None
}

async fn fetch_voices_win() -> Result<Vec<Value>, String> {
    let script = [
        "Add-Type -AssemblyName System.Speech;",
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer;",
        "$s.GetInstalledVoices() | ForEach-Object { $v = $_.VoiceInfo;",
        "[PSCustomObject]@{ Name=$v.Name; Culture=$v.Culture.Name; Gender=$v.Gender } }",
        "| ConvertTo-Json -Compress",
    ]
    .join(" ");
    let out = run_program(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ],
        true,
    )
    .await
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("powershell voices failed".to_string());
    }
    let stdout = output_text(&out);
    let trimmed = stdout.trim();
    let raw: Value = serde_json::from_str(if trimmed.is_empty() { "[]" } else { trimmed })
        .map_err(|e| e.to_string())?;
    let list = if let Some(arr) = raw.as_array() {
        arr.clone()
    } else {
        vec![raw]
    };
    Ok(list
        .into_iter()
        .map(|v| {
            let culture = v
                .get("Culture")
                .and_then(Value::as_str)
                .unwrap_or("en-US")
                .to_string();
            let mut parts = culture.splitn(2, '-');
            let lang = parts.next().unwrap_or("").to_string();
            let country = parts.next().unwrap_or("").to_string();
            let gender = match v.get("Gender") {
                Some(Value::Number(n)) if n.as_i64() == Some(1) => "Male",
                Some(Value::Number(n)) if n.as_i64() == Some(2) => "Female",
                Some(v2) if v2.as_str() == Some("Male") => "Male",
                Some(v2) if v2.as_str() == Some("Female") => "Female",
                _ => "",
            };
            json!({
                "id": v.get("Name").cloned().unwrap_or(Value::Null),
                "name": v.get("Name").cloned().unwrap_or(Value::Null),
                "locale": culture.replace('-', "_"),
                "lang": lang,
                "country": country,
                "gender": gender,
            })
        })
        .collect())
}

/// `fetchLocalDeviceVoices()` asal.
pub async fn fetch_local_device_voices() -> Vec<Value> {
    {
        let cache = VOICES_CACHE.lock().unwrap();
        if let Some(v) = cache.as_ref() {
            return v.clone();
        }
    }
    let voices = if cfg!(windows) {
        fetch_voices_win().await.unwrap_or_default()
    } else {
        fetch_voices_mac().await
    };
    *VOICES_CACHE.lock().unwrap() = Some(voices.clone());
    voices
}

async fn synthesize_mac_or_win(text: &str, voice_id: Option<&str>) -> TtsResult<String> {
    let dir = std::env::temp_dir().join(format!("tts-{}", now_ms()));
    std::fs::create_dir_all(&dir).map_err(|e| TtsError::new(e.to_string()))?;
    let aiff_path = dir.join("out.aiff");
    let mp3_path = dir.join("out.mp3");
    let result: TtsResult<String> = async {
        let args: Vec<String> = match voice_id.filter(|s| !s.is_empty()) {
            Some(v) => vec![
                "-v".to_string(),
                v.to_string(),
                "-o".to_string(),
                aiff_path.to_string_lossy().to_string(),
                text.to_string(),
            ],
            None => vec![
                "-o".to_string(),
                aiff_path.to_string_lossy().to_string(),
                text.to_string(),
            ],
        };
        let say_args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let out = run_program("say", &say_args, false)
            .await
            .map_err(|e| TtsError::new(e.to_string()))?;
        if !out.status.success() {
            return Err(TtsError::new(format!(
                "say failed: {}",
                output_text(&out)
            )));
        }
        let out = run_program(
            "ffmpeg",
            &[
                "-y",
                "-i",
                &aiff_path.to_string_lossy(),
                "-codec:a",
                "libmp3lame",
                "-qscale:a",
                "4",
                &mp3_path.to_string_lossy(),
            ],
            false,
        )
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
        if !out.status.success() {
            return Err(TtsError::new(format!(
                "ffmpeg failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        let buf = tokio::fs::read(&mp3_path)
            .await
            .map_err(|e| TtsError::new(e.to_string()))?;
        Ok(base64_encode(&buf))
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    result
}

/// Adapter `synthesize(text, model)` asal (`noAuth: true`).
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let base64 = synthesize_mac_or_win(args.text, args.model).await?;
    Ok(TtsOutcome::audio(base64, "mp3"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/localDevice.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mac_voice_line() {
        let line = "Alex                en_US    # Meets quality threshold";
        let (name, locale) = parse_mac_line(line).unwrap();
        assert_eq!(name, "Alex");
        assert_eq!(locale, "en_US");
        assert!(parse_mac_line("garbage line").is_none());
    }

    #[tokio::test]
    async fn voices_fail_open_to_empty() {
        // Di Linux sandbox `say` tidak ada -> [] (fail-open seperti asal).
        let v = fetch_local_device_voices().await;
        let _ = v; // selalu Vec (Linux: kosong karena `say` absen)
    }
}
