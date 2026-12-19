# Arsitektur 9router-rs

_Ringkasan sederhana. Kode sumber adalah kebenaran terakhir; dokumen ini menjelaskan alurnya._

9router-rs adalah gateway AI lokal: satu endpoint OpenAI-compatible (`/v1/*`)
untuk banyak provider upstream, plus dashboard Vue untuk mengaturnya.
Backend-nya Rust (Axum), databasenya SQLite (SQLx), frontend-nya Vue 3
yang hasil build-nya (`vue-dist/`) ditanam ke dalam binary lewat `rust-embed`.

## Peta besar

```mermaid
flowchart LR
    CLI[CLI / IDE<br/>Claude Code, Codex, Cursor, Cline...] -->|POST /v1/*| AX[Axum<br/>src/proxy.rs]
    WEB[Browser dashboard] -->|GET / + /api/*| AX
    AX --> CORE[Gateway<br/>src/sse + open-sse]
    CORE --> PROV[Provider upstream<br/>OAuth / API key / gratis]
    AX --> DB[(SQLite<br/>DATA_DIR/db/data.sqlite)]
    CORE --> DB
    AX -. opsional .-> CLOUD[Cloud sync]
```

| Komponen | Lokasi | Tugas |
|---|---|---|
| Router utama | `src/proxy.rs` | Daftarkan `/v1/*`, `/api/*`, fallback SPA. Strip header forwarding dari klien. |
| Frontend ter-embed | `src/embedded_frontend.rs` | Sajikan `vue-dist/` dari binary (`.br` > `.gz` > mentah), SPA fallback untuk path tanpa ekstensi. |
| Entry server | `src/main.rs` | Baca `PORT` (default 20228), buka pool SQLite, pasang semua modul tree. |
| Handler chat aplikasi | `src/sse/handlers/chat.rs` | Parse request, urai combo, loop pilih akun. |
| Inti gateway | `open-sse/handlers/chatCore.rs` | Deteksi format, translate, dispatch executor, retry/refresh, siapkan stream. |
| Executor | `open-sse/executors/` | Panggilan upstream per provider. `default.rs` untuk yang OpenAI-compatible. |
| Translator | `open-sse/translator/` | Format klien <-> format provider, pivot lewat OpenAI. |
| Registry provider | `open-sse/providers/registry/` | Satu file per provider; `index.rs` hasil generate. |
| DB | `src/lib/db/` | Schema, migrasi aditif, repo per entitas. |
| Auth dashboard | `src/lib/auth/`, `src/app/api/auth/` | Cookie sesi JWT dari `JWT_SECRET`. |
| OAuth provider | `src/lib/oauth/` | Login provider (authorization_code / device_code), simpan token ke `providerConnections.data`. |
| RTK token saver | `open-sse/rtk/` | Kompresi `tool_result` sebelum translate. Selalu fail-open. |
| CLI launcher | `cli/` | Binary Rust terpisah: cari server, jalankan, buka browser. |

## Alur request `/v1/chat/completions`

```text
Klien -> POST /v1/chat/completions            (src/proxy.rs)
  -> src/sse/handlers/chat.rs                 parse model/combo, pilih akun
  -> open-sse/handlers/chatCore.rs            deteksi format sumber
       -> RTK cursor (sebelum translate, khusus cursor)
       -> translator: format klien -> format provider
       -> RTK + savers lain (sesudah translate, fail-open)
       -> executors/index.rs getExecutor(provider) -> execute()
            -> upstream (stream SSE diteruskan, tidak di-buffer)
            -> 401/403: refreshCredentials() lalu retry sekali di chatCore
       -> translator: chunk provider -> format klien
  -> SSE/JSON ke klien + catat usage
```

Route gateway yang terdaftar di `src/proxy.rs`: `chat/completions`, `messages`,
`messages/count_tokens`, `responses`, `responses/compact`, `embeddings`,
`images/generations`, `videos/*`, `audio/speech|transcriptions|voices`, `search`,
`web/fetch`, `systemone`, `models` (+ `/v1beta/models`). Route `/v1/{*path}`
yang belum terimplementasi balas **501 JSON** `not_implemented`.

## Fallback combo dan akun

```text
model = combo? --ya--> daftar model combo
       |
       +--tidak--> satu model
                         |
                    pilih akun aktif provider
                         |
                    eksekusi upstream
                         |
              sukses? --ya--> selesai
                         | tidak
              error bisa fallback? --tidak--> balas error
                         | ya
              cooldown akun -> akun lain di provider?
                         | tidak ada
              model berikutnya di combo? --tidak--> semua habis, balas error
```

Keputusan fallback mengikuti `open-sse/services/accountFallback.rs`
(status HTTP + heuristik pesan error).

## Database

- File: `$DATA_DIR/db/data.sqlite` (default `~/.9router-rs`, Windows: `%APPDATA%\9router-rs`).
  Resolusi di `src/lib/db/paths.rs` dan `src/lib/dataDir.rs`: env `DATA_DIR` menang;
  di Windows path Unix diabaikan; bila tidak bisa ditulis, fallback ke default.
- **Tidak membaca `~/.9router` secara otomatis.** Pakai DB lama dengan
  `DATA_DIR=<folder data 9Router>` — skema dan format JSON-nya dipertahankan persis.
- Schema version 2, 11 tabel: `_meta`, `settings`, `providerConnections`,
  `providerNodes`, `proxyPools`, `apiKeys`, `combos`, `kv`,
  `usageHistory`, `usageDaily`, `requestDetails`.
- Nama tabel/kolom/index camelCase dipertahankan apa adanya (itu nama kolom SQLite).
  Kolom JSON (`data`, `models`, `value`, `tokens`, `meta`) tetap TEXT berisi
  JSON string; ditulis/dibaca dengan `serde_json::Value`.
- Migrasi bersifat aditif (`CREATE TABLE IF NOT EXISTS` + tambah kolom hilang),
  bukan rename/drop. Backup schema dibuat sebelum naik versi.
- Saat migrasi pertama, file legacy JSON di dalam `DATA_DIR` diimpor:
  `db.json`, `usage.json`, `disabledModels.json`, `request-details.json`
  (lihat `src/lib/db/migrate.rs`). File aslinya tidak dihapus.
- `src/lib/usageDb.rs` masih stub — jangan asumsikan `usage.json`/`log.txt`
  ditulis runtime Rust sebelum memeriksa kode.

## REST management API (`/api/*`)

Domain yang sudah punya folder handler di `src/app/api/` (bagian terdaftar
di `src/proxy.rs`, sebagian masih balas 501 sampai diisi):
`auth`, `providers`, `provider-nodes`, `connections`, `oauth`, `keys`, `combos`,
`models`, `pricing`, `usage`, `settings`, `cli-tools`, `health`, `version`,
`init`, `shutdown`, `locale`, `tags`, `mcp`, `headroom`, `tunnel`, `pxpipe`,
`proxy-pools`, `media-providers`, `translator`.

Path `/api/*` yang tidak terdaftar balas **JSON 404** `not_found`, bukan HTML SPA.

## OAuth dan refresh token

1. Dashboard minta flow ke `/api/oauth/...` (authorization_code atau device_code,
   mis. Kiro pakai AWS SSO OIDC + registrasi client).
2. Token disimpan sebagai JSON di `providerConnections.data` (nama key sama dengan 9Router asal).
3. Saat request live kena 401/403, executor mencoba `refreshCredentials()`
   lalu retry (di `chatCore`). Tidak ada re-login manual bila refresh berhasil.

## Cloud sync (opsional)

Sinkronisasi provider/combo/settings antar perangkat lewat endpoint cloud
(`BASE_URL` / `CLOUD_URL`, lihat `.env.example`). Bila sync gagal atau tidak
dikonfigurasi, runtime lokal tetap jalan — sync tidak pernah memblokir gateway.

## Keamanan

- `JWT_SECRET` menandatangani cookie sesi dashboard. `INITIAL_PASSWORD`
  (default kode asal `123456`) **wajib diganti** sebelum dipakai sungguhan.
- `API_KEY_SECRET` mengamankan format API key lokal; `MACHINE_ID_SALT` untuk machine id.
- `src/proxy.rs` men-strip `x-forwarded-for`, `x-real-ip`, `x-9r-real-ip`,
  `x-9r-peer-token`, `x-9r-via-proxy` dari klien. Header forwarding hanya
  dipercaya dari reverse proxy loopback; IP klien diturunkan dari socket TCP.
  Perilaku ini berasal dari `custom-server.js` asal (`custom-server.rs` di root
  hanya stub) — jangan hilangkan saat menyentuh kode request/IP/rate-limit.
- Token/API key provider tersimpan di SQLite lokal — lindungi folder `DATA_DIR`
  di level file system. Jangan aktifkan request log penuh di production tanpa sadar.

## Environment penting

| Variabel | Default | Keterangan |
|---|---|---|
| `PORT` | `20228` | Port server (invalid -> fallback 20228). |
| `HOSTNAME` | semua interface | Host bind (Docker: `0.0.0.0`). |
| `DATA_DIR` | `~/.9router-rs` | Folder database + file runtime. |
| `JWT_SECRET` | wajib diisi | Secret cookie sesi. |
| `INITIAL_PASSWORD` | `123456` (asal) | Password pertama; wajib override. |
| `API_KEY_SECRET`, `MACHINE_ID_SALT` | — | Hashing API key / machine id. |
| `BASE_URL`, `CLOUD_URL` | `http://localhost:20228`, `https://9router.com` | Cloud sync (server-side). `NEXT_PUBLIC_*` didukung untuk kompatibilitas. |
| `HTTP(S)_PROXY`, `ALL_PROXY`, `NO_PROXY` | — | Proxy keluar ke upstream (termasuk varian lowercase). |
| `ENABLE_REQUEST_LOGS` | `false` | Log request penuh (sensitif). |
| `SEARXNG_URL` | — | Endpoint web search bawaan. |

Daftar lengkap: `.env.example`.

## Catatan yang diketahui

1. Sebagian route `/v1` dan `/api` masih balas 501/404 — porting berjalan per modul.
   Cek `src/proxy.rs` untuk status terkini, bukan dokumen ini.
2. Upstream biner tidak round-trip lewat translator: kiro (AWS EventStream),
   cursor (protobuf), commandcode (NDJSON) ditangani di executor masing-masing.
3. `open-sse/rtk/` dan headroom memutasi body request in-place dan **fail-open**:
   error -> request asli diteruskan; hasil `is_error` tidak pernah dikompresi.
4. Format gambar/embedding/TTS/STT/video/search mengikuti handler per modalitas
   di `open-sse/handlers/`; self-hosted membaca `providerSpecificData.baseUrl` per koneksi.
