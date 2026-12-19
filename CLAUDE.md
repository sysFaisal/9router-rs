# CLAUDE.md

Panduan singkat untuk AI agent dan kontributor yang bekerja di repo ini.
Detail arsitektur ada di `docs/ARCHITECTURE.md` dan aturan stack di `TECH_STACK.md`.

## Apa ini

**9router-rs** — port Rust + Vue dari 9Router (aslinya Next.js + JavaScript).
Gateway AI lokal dengan satu endpoint OpenAI-compatible (`/v1/*`), dashboard Vue,
routing ke 40+ provider upstream dengan terjemahan format, fallback combo/model,
fallback multi-akun, manajemen kredensial OAuth/API-key, auto-refresh token,
tracking kuota/usage, dan cloud sync opsional.

Dua binary Rust di repo ini (versi di `Cargo.toml` root dan `cli/Cargo.toml`, keduanya 0.5.123):

- **Server** (root `Cargo.toml`, package `router9-rs`, binary `9router-rs`) — Axum + SQLx/SQLite + Vue ter-embed (`rust-embed`).
- **CLI launcher** (`cli/`, package `router9-rs-cli`, binary `9router-rs`) — mencari binary server, meneruskan `--port`/`--host`/`DATA_DIR`, membuka dashboard. `connect`/`show`/`xai video` jalan tanpa server lokal.

Struktur folder dipertahankan 1:1 dengan 9router asal:
`src/` (backend Rust + frontend Vue), `open-sse/` (engine routing/translator Rust), `cli/` (launcher Rust), `tests/`.

## Perintah

Dari root repo:

```bash
cp .env.example .env                 # ganti JWT_SECRET + INITIAL_PASSWORD
npm install                          # frontend Vue (dev saja, bukan runtime)
npm run build                        # Vue → vue-dist/ (dibaca rust-embed saat build Rust)
cargo build --release                # binary target/release/9router-rs, Vue ter-embed
./target/release/9router-rs               # port 20228, dashboard di http://localhost:20228
npm run dev                          # Vite :5173, proxy /api + /v1 → localhost:20228
cargo run                            # backend saja (dev, tanpa embed)
cargo test --test harness            # test integrasi Rust (tests/harness.rs)
docker build -t 9router-rs .              # multi-stage: Node build Vue → Rust → Debian slim
```

- Port default **20228** (dashboard di `/`, API di `/v1`).
- Tidak ada lint khusus di repo ini; validasi lewat `cargo build` + `cargo test --test harness` + `npm run build`.
- Bun **bukan** toolchain proyek ini — frontend dibangun dengan npm/Vite (lihat Dockerfile). Jangan tambahkan perintah Bun ke dokumentasi atau script.

CLI launcher (`cli/`):

```bash
cd cli && cargo build --release
./target/release/9router-rs               # jalankan server + buka browser
./target/release/9router-rs connect       # tanpa server lokal
```

Tests (Rust, di `tests/`):

```bash
cargo test --test harness            # registry + translator fixture contracts
cargo test                           # unit test binary + harness target
```

`autotests = false` di `Cargo.toml` root — hanya target `harness`
(`tests/harness.rs`) yang terdaftar. Sisanya di `tests/` adalah mirror stub
`ponytail:` dari suite vitest asal, belum dikonversi satu per satu.
Suite asal 9router: ~938 pass / ~64 fail dari 520 file `*.test.js` —
jangan jadikan target hijau; lihat `tests/README.md`.

## Arsitektur (ringkas)

Baca `docs/ARCHITECTURE.md` untuk detail. Alur request:

```
Browser / CLI tool
  → Axum router (src/proxy.rs): /v1/* gateway, /api/* management API, sisanya SPA Vue (embedded_frontend.rs)
  → src/sse/handlers/chat.rs        (parse, expansion combo, loop pemilihan akun)
  → open-sse/handlers/chatCore.rs   (deteksi format sumber, translate, dispatch executor, retry/refresh, setup stream)
  → open-sse/executors/*            (panggilan upstream per provider; default.rs untuk provider OpenAI-compatible)
  → open-sse/translator/*           (format klien ↔ format provider)
  → SSE kembali ke klien
```

`src/sse/` adalah glue sisi aplikasi; `open-sse/` adalah engine provider-agnostic
(juga bisa dipakai standalone). Sadari batas ini saat mengedit.

### Translator engine (`open-sse/translator/`)

- Pivot lewat **OpenAI sebagai format antara**. Translator yang terdaftar pada pasangan
  `source:target` persis (mis. `claude:kiro`) berjalan sebagai **direct route**,
  melewati double-hop yang lossy. Utamakan direct route untuk pasangan rapuh
  (thinking block, tool id, gambar non-base64, `is_error`).
- Translator **self-register** via `register(from, to, reqFn, resFn)` sebagai efek
  samping import — file translator baru **wajib** diimpor di
  `open-sse/translator/index.rs` atau tidak akan pernah jalan.
- Jangan hardcode string role/block/model — pakai konstanta di
  `open-sse/translator/schema/` dan `open-sse/config/`. Config-driven dan DRY adalah konvensi wajib di sini.

### Provider registry (`open-sse/providers/registry/*`)

- Satu file per provider. `providers/registry/index.rs` adalah daftar import statis
  **hasil generate** — regenerate, jangan edit manual.
- Tambah provider: salin `providers/REGISTRY_TEMPLATE.js` asal, tambahkan model ke
  `config/providerModels.js` asal. Tambah executor hanya untuk upstream non-OpenAI-compatible.

### Persistence

State utama adalah SQLite via SQLx di `$DATA_DIR/db/data.sqlite`
(default `~/.9router-rs`; resolusi di `src/lib/db/paths.rs` + `src/lib/dataDir.rs`).
Schema version 2, 11 tabel — lihat bagian "Database" di `PLAN.md`:

- Nama tabel/kolom/index **persis** seperti schema.js asal (`providerConnections`,
  `authType`, `createdAt` tetap camelCase — itu nama kolom SQLite, bukan gaya Rust).
- Kolom JSON (`data`, `models`, `value`, `tokens`, `meta`) tetap TEXT berisi JSON string
  dengan nama key yang sama. Di Rust: `serde_json::Value`.
- `src/lib/localDb.rs` adalah shim kompatibilitas yang re-export `src/lib/db/index.rs`.
  Di Rust pakai modul `crate::...db...` mengikuti pola file asal. Logika per-entitas di `src/lib/db/repos/*`.
- Data `~/.9router` **tidak** dibaca otomatis. Untuk memakai DB lama, arahkan
  `DATA_DIR` ke folder data 9Router tersebut. File legacy JSON `db.json`,
  `usage.json`, `disabledModels.json`, `request-details.json` di dalam
  `DATA_DIR` tetap diimpor saat migrasi pertama (lihat `src/lib/db/migrate.rs`).
- `src/lib/usageDb.rs` saat ini stub (7 baris) — jangan asumsikan `usage.json`/`log.txt`
  ditulis runtime Rust sebelum memeriksanya di kode.

### RTK token saver (`open-sse/rtk/`)

Hook pra-translate yang mengompresi konten `tool_result` in-place untuk memotong token.
**Fail-open**: error apa pun mengembalikan null dan body dibiarkan utuh — jangan pernah
throw keluar dari hook ini. Melewati hasil `is_error`/`status:"error"` untuk menjaga jejak error.

## Konvensi & jebakan

- Rust (backend + cli) dan JavaScript/Vue (frontend `src/`). Frontend: Vue 3 SFC,
  lokasi 1:1 dengan komponen React asal di `src/app/`, state Pinia, alias `@` → `src/`
  (di `vite.config.js`).
- Porting 1:1, bukan rewrite: nama file, nama fungsi, nama kolom DB, nama key JSON,
  dan urutan logika mengikuti file asal 9router. Perbedaan hanya yang dipaksa bahasa.
  Kalau menemukan bug di asal, port apa adanya dulu dan catat — jangan diam-diam
  "diperbaiki" jadi struktur baru. Detail: `PLAN.md`.
- Frontend statis `vue-dist/` di-embed ke binary lewat `rust-embed`
  (`src/embedded_frontend.rs`). Build release membaca bytes tertanam; build debug
  membaca folder dari disk. Jangan serve `dist/` dari disk di production.
- Router utama ada di `src/proxy.rs`. Route `/api/*` yang belum terdaftar balas
  JSON 404 `not_found` (bukan SPA); gateway `/v1/{*path}` yang belum terimplementasi
  balas JSON 501 `not_implemented`. Keduanya pesan jelas — bukan halaman kosong.
- `custom-server.rs` di root adalah stub port dari `custom-server.js` asal;
  perilaku strip header diteruskan di `src/proxy.rs` (lihat di bawah). Jangan
  kembalikan logika apa pun ke file stub itu tanpa memeriksa `proxy.rs`.
- Keamanan header: `src/proxy.rs` men-strip `x-forwarded-for`/`x-real-ip`/
  `x-9r-real-ip`/`x-9r-peer-token`/`x-9r-via-proxy` dari klien; header forwarding
  dipercaya hanya dari reverse proxy loopback. IP klien diturunkan dari socket TCP.
  **Pertahankan perilaku ini** saat menyentuh kode request/IP/rate-limit.
- Env sensitif: `JWT_SECRET` (cookie sesi), `INITIAL_PASSWORD` (default `123456` —
  wajib override), `API_KEY_SECRET`, `MACHINE_ID_SALT`, `DATA_DIR`.
  Kontrak env lengkap ada di `.env.example` dan matriks env di `docs/ARCHITECTURE.md`.
- Upstream biner/protobuf (kiro EventStream, cursor protobuf, commandcode NDJSON)
  tidak round-trip lewat OpenAI — ditangani di executor masing-masing, bukan translator.
- **Keamanan dulu untuk PR**: keamanan adalah prioritas tertinggi saat review/buat PR.
  Audit autentikasi, penyimpanan token/kredensial, manipulasi header
  (`X-Forwarded-For`), dan risiko SSRF sebelum logika fungsional. Selalu sertakan
  peringatan keamanan eksplisit saat melaporkan review PR atau perubahan ke user.
- Versioning: root dan `cli/` divetrsikan terpisah; perubahan dicatat di `CHANGELOG.md`.
  Gaya commit Conventional Commits (`fix(translator): …`, `feat(...)`).
