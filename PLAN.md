# 9router-rs — Rencana Pengembangan

## Status

- Stack: **Rust + Axum + SQLx/SQLite + Vue 3 + Vite**. npm hanya untuk build/dev frontend.
  Binary Rust tidak butuh Node. Lihat `TECH_STACK.md`.
- Struktur folder 1:1 dengan 9Router asal (Next.js + JS). Frontend `vue-dist/`
  di-embed ke binary lewat `rust-embed` (`src/embedded_frontend.rs`).
- Sudah terport: backend `src/` mayoritas Rust (termasuk router `src/proxy.rs`),
  seluruh `open-sse/` sudah Rust, `cli/` sudah launcher Rust.
  Frontend Vue di `src/app/`; sebagian file JS kecil masih ada (`src/main.js`,
  router, constants, i18n) sebagai bagian app Vue.
- Port: **20228**. UI + Tailwind/CSS diambil utuh dari 9Router asal.

## Prinsip

1. **Satu agent = satu folder owner.** Tidak ada dua agent edit folder sama.
2. **Kontrak dulu, paralel kemudian.** Scaffold (Fase 0) selesai sebelum kerja paralel.
3. **Porting 1:1, bukan rewrite.** Nama file, fungsi, kolom DB, key JSON, dan urutan
   logika mengikuti file asal 9Router. Perbedaan hanya yang dipaksa bahasa
   (JS `async/await` -> Rust `async fn`, React hooks -> Vue `ref`/`computed`,
   `fetch` -> `reqwest`). Dilarang "memperbaiki" arsitektur atau menyederhanakan
   logika tanpa persetujuan eksplisit. Bug di asal diport apa adanya dulu, lalu dicatat.
4. **Semua agent baca** `TECH_STACK.md` + `CLAUDE.md` + `docs/ARCHITECTURE.md`
   (+ `open-sse/AGENTS.md` bila menyentuh `open-sse/`) sebelum mulai.

## Konvensi yang tidak boleh dilanggar

| Hal | Aturan |
|---|---|
| Port | **20228** di mana-mana (`PORT=20228`, `BASE_URL=http://localhost:20228`), supaya bisa jalan berdampingan dengan 9Router. |
| DB | SQLite via SQLx, DB di `$DATA_DIR/db/data.sqlite`. Schema v2, 11 tabel. Migrasi aditif, bukan destruktif. Detail di bagian "Database" bawah. |
| Data lama | 9router-rs **tidak** membaca `~/.9router` otomatis. Untuk memakai DB 9Router lama, arahkan `DATA_DIR` ke folder data tersebut. Skema + format JSON dipertahankan persis supaya file lama tetap terbaca. |
| Kode 1:1 | Nama file/fungsi/kolom/key JSON/urutan logika ikut asal. Hanya beda yang dipaksa bahasa. |
| Frontend | Vue 3 SFC, lokasi 1:1. State Pinia (pengganti ZustandStore asal). Class Tailwind sama persis — **jangan redesign**. |
| CSS | `src/app/globals.css` asal dipakai utuh, diimpor dari entry Vue (`src/main.js`). Token brand orange `#e56a4a` dipertahankan. |
| Router | Semua route didaftarkan di `src/proxy.rs`. `/api/*` tak terdaftar -> JSON 404; `/v1/{*path}` belum terimplementasi -> JSON 501. Jangan balik ke fallback SPA untuk `/api/*`. |
| CLI | `cli/` adalah launcher Rust (`9router-rs-cli`). Kontrak: port default 20228, data dir default `~/.9router-rs`. |

## Database

Sumber kebenaran: `src/lib/db/schema.rs` (`SCHEMA_VERSION = 2`), disalin persis
dari schema.js asal 9Router.

Aturan keras untuk siapa pun yang menyentuh `src/lib/db/`:

1. **Nama tabel, kolom, tipe, dan index persis sama** dengan `TABLES` di `schema.rs`:
   `_meta`, `settings`, `providerConnections`, `providerNodes`, `proxyPools`,
   `apiKeys`, `combos`, `kv`, `usageHistory`, `usageDaily`, `requestDetails`.
   Jangan snake_case-kan kolom (`providerConnections`, `authType`, `createdAt`,
   `isActive` tetap camelCase — itu nama kolom SQLite, bukan gaya Rust).
2. **`_meta` sama**: `schemaVersion`, `backupSchemaVersion`, `appVersion`,
   `totalRequestsLifetime`. Jangan buat key `_meta` baru dengan arti baru.
3. **Kolom JSON** (`data`, `models`, `value`, `tokens`, `meta`) tetap TEXT berisi
   JSON string dengan key yang sama persis (`providerConnections.data` dsb.).
   Di Rust pakai `serde_json::Value` untuk baca/tulis.
4. **Lokasi file**: `$DATA_DIR/db/data.sqlite` (default `~/.9router-rs`), backup di
   `$DATA_DIR/db/backups/`. Resolusi `DATA_DIR` di `src/lib/db/paths.rs` +
   `src/lib/dataDir.rs`: env menang; path Unix di Windows diabaikan; tidak bisa
   ditulis -> fallback default. **Tidak ada pembacaan otomatis dari `~/.9router`.**
5. **Migrasi aditif**: `CREATE TABLE IF NOT EXISTS` + tambah kolom hilang
   (`src/lib/db/migrate.rs`), bukan `DROP`/rename. Backup schema dibuat sebelum
   naik versi. File legacy JSON di dalam `DATA_DIR` (`db.json`, `usage.json`,
   `disabledModels.json`, `request-details.json`) diimpor saat migrasi pertama;
   file aslinya tidak dihapus.
6. **Dilarang**: ORM/entity baru, tabel bantu dengan nama baru, kolom snake_case
   baru, migrasi destruktif ke DB user.

Kriteria verifikasi (wajib dijalankan Agent A):
- Buka salinan DB 9Router lama dengan `DATA_DIR` menunjuk folder data tersebut ->
  semua tabel terbaca, `providerConnections` utuh.
- Tulis satu connection baru lewat 9router-rs -> baca lagi, format JSON sama seperti asal.
- `sqlite3 data.sqlite .schema` sebelum/sesudah 9router-rs jalan harus identik.

## Fase yang sudah dikerjakan

| Fase | Isi | Status |
|---|---|---|
| 0 | Scaffold: `Cargo.toml`, `package.json`, `vite.config.js`, `index.html`, `src/main.rs`, `src/proxy.rs`, `src/main.js` | Selesai |
| 1A | DB layer `src/lib/db/**` (`schema.rs`, `paths.rs`, `driver.rs`, `migrate.rs`, `repos/*`) | Selesai (port 1:1, verifikasi di atas) |
| 1B | Auth dashboard `src/lib/auth/**` + `src/app/api/auth/**` (JWT cookie dari `JWT_SECRET`) | Selesai bertahap — cek `src/proxy.rs` untuk route aktif |
| 2 | Frontend shell Vue + Tailwind (layout, router, komponen dasar, Pinia store) | Selesai bertahap |
| 3 | Gateway inti `src/app/api/v1/**` + `src/sse/**` + `open-sse/handlers/**` (streaming, bukan buffer) | Route terdaftar di `proxy.rs`; `/v1/{*path}` lain 501 |
| 4 | Provider engine `open-sse/**`: registry, executors (`default.rs` dulu, khusus belakangan), translator pivot OpenAI | Selesai bertahap |
| 5 | OAuth provider `src/lib/oauth/**`: gemini-cli (authorization_code), opencode-console & kiro (device_code) | Selesai bertahap |
| 6 | Dashboard feature per area (overview/usage, providers, combos/keys/settings, cli-tools/mitm/basic-chat, quota/token-saver/dll) | Per area, paralel |
| 7 | Pelengkap: tunnel, headroom, pxpipe, mcp, updater, MITM, test port | Berjalan — test aktif: `cargo test --test harness` |

## Urutan eksekusi (untuk agent paralel)

```text
Fase 0 ──┬─▶ Fase 1A DB        ──┐
         ├─▶ Fase 1B Auth       ──┼─▶ Fase 3 Gateway ─▶ Fase 4 Provider
         ├─▶ Fase 2 Frontend    ──┘
         └─▶ Fase 5 OAuth (setelah Fase 1A)
                                    Fase 6 Dashboard (paralel per area)
                                    Fase 7 Pelengkap
```

| Blok | Owner folder |
|---|---|
| 0 | root (`Cargo.toml`, `package.json`, `vite.config.js`, `index.html`, `src/main.rs`, `src/proxy.rs`, `src/main.js`) |
| 1A | `src/lib/db/**` |
| 1B | `src/lib/auth/**`, `src/app/api/auth/**` |
| 2 | `src/app/layout.vue`, `src/app/(dashboard)/layout.vue`, `src/app/page.vue`, `src/app/login/page.vue`, `src/shared/components/**`, `src/store/**` |
| 3 | `src/app/api/v1/**`, `src/sse/**`, `open-sse/handlers/**` |
| 4 | `open-sse/**` selain `handlers/` |
| 5 | `src/lib/oauth/**`, `src/app/api/oauth/**` |
| 6 | per area dashboard + API pendampingnya |
| 7 | `src/lib/tunnel/**`, `headroom/**`, `pxpipe/**`, `mcp/**`, `updater/**`, `src/mitm/**`, `tests/**` |

Kontrak bersama hanya di `src/proxy.rs` (router) + `src/main.rs` (AppState).
Perubahan signature `AppState` butuh koordinasi semua agent.

## Pola eksekusi batch

- **Satu worktree + satu branch per worker.** Folder owner tidak berubah,
  tidak ada tabrakan file, commit/push per worker tetap.
- **Satu `CARGO_TARGET_DIR` bersama** untuk semua worktree satu batch
  (mis. `/data/tmp/opencode/9router-rs-target`). Worker tidak menjalankan `cargo`
  tanpa env itu. Dilarang `cargo clean` (menghapus target bersama) dan
  dilarang membunuh proses cargo worker lain.
- **Satu reviewer besar per batch**, bukan reviewer per worker. Setelah semua
  worker selesai, satu reviewer memeriksa semua diff terhadap folder owner +
  JS asal, lalu koordinator merge dan wiring tree-root (`src/main.rs`) sekali di `main`.
- **Worktree dihapus segera setelah merge.** Branch dipertahankan;
  worktree batch yang sudah merged tetapi belum dihapus adalah kebocoran storage utama.

## Aturan main untuk semua agent

- **Jangan edit folder milik agent lain.** Kalau butuh di luar owner, tulis sebagai
  catatan di PR/commit message, jangan diam-diam edit.
- **Verifikasi tiap blok:** `cargo build` + `npm run build` hijau sebelum lapor selesai.
  `/v1/*` wajib streaming, jangan buffer penuh.
- **Keamanan dulu:** auth, penyimpanan token, header `X-Forwarded-For`, SSRF.
  `src/proxy.rs` men-strip header forwarding dari klien dan hanya memercayai
  reverse proxy loopback (port dari `custom-server.js` asal) — jangan hilangkan.
- **Jangan redesign UI.** Ambil class Tailwind + `globals.css` dari 9Router apa adanya.
- **Porting 1:1:** komentar `//! port dari 9router ...` pada file dipertahankan.
  Nama fungsi, kolom DB, key JSON, urutan langkah mengikuti asal.
- **Port 20228** di kode baru. File salinan lama yang menyebut port lain abaikan —
  yang aktif adalah env `PORT` + default di `src/main.rs` = 20228.

## Yang sengaja tidak dikerjakan

- `gitbook/` — Next.js terpisah, bukan bagian app (tidak di-mirror).
- WASM — ditolak, lihat `TECH_STACK.md`.
- Service frontend terpisah untuk auth — ditolak, auth di Rust via `reqwest`.
- Pembacaan otomatis `~/.9router` — ditolak; pakai `DATA_DIR` eksplisit bila perlu DB lama.
