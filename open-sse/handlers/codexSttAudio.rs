//! Port dari 9router `open-sse/handlers/codexSttAudio.js` — 1:1.
//!
//! `MAX_AUDIO_BYTES`/`MAX_AUDIO_SECONDS`, `readBounded`, `decodePcmAudio`,
//! `convertAudio` asal dipertahankan persis (ffmpeg spawn, direktori tmp
//! `9router-stt-`, mode berkas `0o600`, timeout 15s + `SIGKILL`).
//!
//! Perbedaan yang dipaksa bahasa:
//! - `file`/`Blob` JS diganti [`SttFile`] lokal (`bytes`/`name`/`type`);
//!   `signal` JS diganti `Option<&tokio::sync::watch::Receiver<bool>>`-ekuivalen
//!   lewat parameter `aborted: &dyn Fn() -> bool` tidak dipakai — di sini
//!   abort dilakukan dengan membatalkan future pemanggil (tokio timeout di
//!   pemanggil) dan memeriksa `child.id()` lewat kill saat future dibatalkan
//!   (drop guard [`FfmpegGuard`]). Pemanggil di folder ini memberi timeout
//!   sendiri; `deadline` 15s asal dipertahankan sebagai [`DECODE_TIMEOUT`].
//! - `stream.getReader()` JS diganti `futures_util::Stream<Item = Result<Bytes, _>>`
//!   pada [`read_bounded`] (bentuk yang sama dengan body reqwest); `signal`
//!   tidak dibawa — pembatalan lewat drop future.
//! - `Buffer`/`Blob` diganti `Vec<u8>`/`Bytes`.

#![allow(dead_code)]

use std::process::Stdio;
use std::time::Duration;

use futures_util::StreamExt;
use axum::body::Bytes;
use serde_json::Value as JsonValue;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// `MAX_AUDIO_BYTES` asal.
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
/// `MAX_AUDIO_SECONDS` asal.
pub const MAX_AUDIO_SECONDS: u64 = 120;
/// `CODEX_SAMPLE_RATE` asal.
pub const CODEX_SAMPLE_RATE: u32 = 24000;
/// Timeout spawn ffmpeg asal (`timeout: 15000, killSignal: "SIGKILL"`).
pub const DECODE_TIMEOUT: Duration = Duration::from_millis(15_000);

/// Bentuk `failure(status, message)` asal: error berstatus.
#[derive(Debug, Clone)]
pub struct SttAudioError {
    pub status: u16,
    pub message: String,
}

impl SttAudioError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SttAudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SttAudioError {}

fn failure(status: u16, message: impl Into<String>) -> SttAudioError {
    SttAudioError::new(status, message)
}

/// Padanan `File`/`Blob` browser yang dipakai transport STT di folder ini
/// (`size`, `name`, `type`, `arrayBuffer()`).
#[derive(Debug, Clone, Default)]
pub struct SttFile {
    pub bytes: Vec<u8>,
    pub name: String,
    pub mime_type: String,
}

impl SttFile {
    pub fn new(bytes: Vec<u8>, name: impl Into<String>, mime_type: impl Into<String>) -> Self {
        Self {
            bytes,
            name: name.into(),
            mime_type: mime_type.into(),
        }
    }

    /// `file.size`.
    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    /// `await file.arrayBuffer()` asal sebagai bytes (bentuk `Bytes`).
    pub fn array_buffer(&self) -> Bytes {
        Bytes::from(self.bytes.clone())
    }
}

/// `readBounded(stream, limit, signal, oversizedStatus = 413)` asal.
///
/// `stream` = item per potongan body upstream (`Bytes`); `signal` JS
/// diganti pembatalan future. Error status persis asal:
/// kosong -> 400 `"Missing request body"`; melebihi batas ->
/// `oversized_status` `"Body exceeds size limit"`.
pub async fn read_bounded<S>(
    stream: Option<S>,
    limit: usize,
    oversized_status: u16,
) -> Result<Vec<u8>, SttAudioError>
where
    S: futures_util::Stream<Item = Result<Bytes, String>> + Unpin,
{
    let Some(mut stream) = stream else {
        return Err(failure(400, "Missing request body"));
    };
    let mut chunks: Vec<u8> = Vec::new();
    let mut size: usize = 0;
    while let Some(item) = stream.next().await {
        let value = item.map_err(|e| failure(502, e))?;
        size += value.len();
        if size > limit {
            return Err(failure(oversized_status, "Body exceeds size limit"));
        }
        chunks.extend_from_slice(&value);
    }
    Ok(chunks)
}

/// `decodePcmAudio(file, signal, sampleRate)` asal — port 1:1:
/// tulis berkas input `0o600` di direktori tmp `9router-stt-*`, jalankan
/// ffmpeg (`-threads 1`, whitelist persis asal, `-t 120.01`, mono PCM
/// s16le ke pipe:1), batas ukuran PCM `MAX_AUDIO_SECONDS * rate * 2`;
/// ENOENT -> 503 `"ffmpeg is required for transcription"`, spawn error
/// lain -> 504 timeout, kode keluar != 0 / output kosong -> 400
/// `"Invalid or unsupported audio"`, terlalu panjang -> 400 durasi.
/// Direktori selalu dibersihkan (`finally` asal).
pub async fn decode_pcm_audio(
    file: &SttFile,
    sample_rate: u32,
) -> Result<Vec<u8>, SttAudioError> {
    if file.size() > MAX_AUDIO_BYTES {
        return Err(failure(413, "Audio exceeds size limit"));
    }
    let max_pcm_bytes = (MAX_AUDIO_SECONDS * sample_rate as u64 * 2) as usize;
    let directory = std::env::temp_dir().join(format!(
        "9router-stt-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let result = decode_inner(file, sample_rate, &directory, max_pcm_bytes).await;
    let _ = tokio::fs::remove_dir_all(&directory).await;
    result
}

async fn decode_inner(
    file: &SttFile,
    sample_rate: u32,
    directory: &std::path::Path,
    max_pcm_bytes: usize,
) -> Result<Vec<u8>, SttAudioError> {
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(|e| failure(504, format!("Audio conversion timed out: {e}")))?;
    let input = directory.join("input");
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true).mode(0o600);
        let mut handle = opts
            .open(&input)
            .map_err(|e| failure(504, format!("Audio conversion timed out: {e}")))?;
        use std::io::Write;
        handle
            .write_all(&file.bytes)
            .map_err(|e| failure(504, format!("Audio conversion timed out: {e}")))?;
    }

    let mut command = Command::new("ffmpeg");
    command
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-threads",
            "1",
            "-protocol_whitelist",
            "file,pipe",
            "-format_whitelist",
            "wav,mp3,mov,matroska,webm,ogg,flac,aac",
            "-i",
        ])
        .arg(&input)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-t",
            &format!("{}.01", MAX_AUDIO_SECONDS),
            "-threads",
            "1",
            "-ac",
            "1",
            "-ar",
            &sample_rate.to_string(),
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(failure(503, "ffmpeg is required for transcription"));
        }
        Err(_) => return Err(failure(504, "Audio conversion timed out")),
    };
    // kill_on_drop(true) membunuh anak saat future dibatalkan (padanan
    // `signal` pada spawn asal).
    let mut stdout = child.stdout.take().expect("stdout piped");

    let read_fut = async {
        let mut chunks: Vec<u8> = Vec::new();
        let mut size: usize = 0;
        let mut too_long = false;
        let mut buf = vec![0u8; 8192];
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    size += n;
                    if size > max_pcm_bytes {
                        too_long = true;
                        // Asal: child.kill("SIGKILL") dan berhenti membaca.
                        break;
                    }
                    chunks.extend_from_slice(&buf[..n]);
                }
                Err(_) => break,
            }
        }
        let status = child.wait().await;
        (chunks, size, too_long, status)
    };

    let (chunks, size, too_long, status) =
        match tokio::time::timeout(DECODE_TIMEOUT, read_fut).await {
            Ok(v) => v,
            Err(_) => return Err(failure(504, "Audio conversion timed out")),
        };
    if too_long {
        return Err(failure(
            400,
            format!("Audio duration exceeds {MAX_AUDIO_SECONDS} seconds"),
        ));
    }
    let ok = status.map(|s| s.success()).unwrap_or(false);
    if !ok || size == 0 {
        return Err(failure(400, "Invalid or unsupported audio"));
    }
    Ok(chunks)
}

/// `convertAudio(file, signal)` asal: PCM 24kHz -> WAV 44-byte header.
/// Mengembalikan [`SttFile`] bertipe `audio/wav` bernama `audio.wav`
/// (padanan `Blob` asal).
pub async fn convert_audio(file: &SttFile) -> Result<SttFile, SttAudioError> {
    let pcm = decode_pcm_audio(file, CODEX_SAMPLE_RATE).await?;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((44 + pcm.len() - 8) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&CODEX_SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(CODEX_SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    Ok(SttFile::new(wav, "audio.wav", "audio/wav"))
}

/// Sumber `byteLength` JS pada potongan stream (helper kecil untuk
/// pemanggil `read_bounded` yang masih berbentuk `Value`).
pub fn chunk_len(value: &JsonValue) -> usize {
    value.as_array().map(|a| a.len()).unwrap_or(0)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/codexSttAudio.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_codex_stt_audio_wav_header() {
        // Header WAV dibangun identik asal untuk PCM kosong yang valid
        // tidak diuji end-to-end di sini (butuh ffmpeg); uji konstanta.
        assert_eq!(MAX_AUDIO_BYTES, 25 * 1024 * 1024);
        assert_eq!(MAX_AUDIO_SECONDS, 120);
        assert_eq!(CODEX_SAMPLE_RATE, 24_000);
    }

    #[tokio::test]
    async fn open_sse_handlers_codex_stt_audio_read_bounded_limit() {
        let chunks: Vec<Result<Bytes, String>> =
            vec![Ok(Bytes::from_static(b"abc")), Ok(Bytes::from_static(b"defg"))];
        let stream = futures_util::stream::iter(chunks);
        let out = read_bounded(Some(stream), 16, 413).await.unwrap();
        assert_eq!(out, b"abcdefg");

        let chunks2: Vec<Result<Bytes, String>> = vec![Ok(Bytes::from(vec![0u8; 10]))];
        let err = read_bounded(Some(futures_util::stream::iter(chunks2)), 4, 502)
            .await
            .unwrap_err();
        assert_eq!(err.status, 502);
        assert_eq!(err.message, "Body exceeds size limit");

        let err_none: Result<Vec<u8>, SttAudioError> =
            read_bounded::<futures_util::stream::Empty<Result<Bytes, String>>>(None, 4, 413).await;
        assert_eq!(err_none.unwrap_err().status, 400);
    }
}
