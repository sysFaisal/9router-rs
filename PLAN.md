# 9road — Development Plan untuk AI Agent Paralel

> Status stack: **Rust + Axum + SQLx/SQLite + Vue 3 + Vite**, Bun hanya toolchain dev frontend.
> Lihat `TECH_STACK.md`. Struktur folder 1:1 dengan 9router asal.
> Port jalan: **20228**. UI + Tailwind/CSS diambil utuh dari 9router.

## Prinsip

1. **Satu agent = satu folder owner.** Tidak ada dua agent edit folder sama.
2. **Kontrak dulu, paralel kemudian.** Fase 0 (scaffold) dikerjakan satu agent,
   setelah itu agent lain jalan paralel tanpa tabrakan file.
3. **Stub diisi bertahap.** Semua file `.rs`/`.vue` sekarang stub 1:1 hasil mirror.
   Agent owner tugasnya mengisi stub di foldernya — bukan buat file baru di luar daftar.
4. **Semua agent baca** `TECH_STACK.md` + `CLAUDE.md` + `docs/ARCHITECTURE.md`
   + `open-sse/AGENTS.md` (kalau menyentuh `open-sse/`) sebelum mulai.
5. **Porting 1:1, bukan rewrite.** Kode Rust/Vue ditulis mengikuti file aslinya
   baris-per-baris: nama file, nama fungsi, nama kolom, nama variabel JSON,
   dan urutan logika dipertahankan. Perbedaan hanya yang dipaksa bahasa
   (JS `async/await` → Rust `async fn`, React hooks → Vue `ref/computed`,
   `fetch` → `reqwest`). Dilarang "memperbaiki" arsitektur, mengganti nama
   konsep, atau menyederhanakan logika tanpa persetujuan eksplisit.
   Detail aturan DB ada di bagian "Database harus sama" di bawah.
6. **Database harus sama persis.** Lihat bagian khusus di bawah. DB 9router
   lama (`~/.9router/db/data.sqlite`) harus bisa dibuka 9road tanpa konversi,
   dan sebaliknya.

## Konvensi yang tidak boleh dilanggar

| Hal | Aturan |
|---|---|
| Port | **20228** (bukan 20128 milik 9router — beda port supaya bisa jalan berdampingan dan terbukti bukan copy config mentah). `PORT=20228`, `BASE_URL=http://localhost:20228`. |
| Kompatibilitas config | File `~/.9router/db/data.sqlite`, env (`JWT_SECRET`, `INITIAL_PASSWORD`, `DATA_DIR`, `API_KEY_SECRET`), dan format `providerConnections.data` JSON **harus kompatibel** dengan 9router asal. 9road harus bisa membaca DB 9router yang sudah ada tanpa migrasi destruktif. |
| DB | SQLite via SQLx. Schema mengikuti `src/lib/db/schema.js` (`SCHEMA_VERSION = 2`, 9 tabel). `src/lib/localDb.js` asal = shim ke `src/lib/db/index.js` → di Rust tetap satu modul `src/lib/db/`. Detail wajib di bagian "Database harus sama". |
| Kode 1:1 | Nama file, fungsi, kolom, key JSON, dan urutan logika mengikuti file asal. Hanya beda yang dipaksa bahasa. Bukan rewrite. |
| Frontend | Vue 3 SFC, lokasi 1:1. State pakai Pinia (pengganti ZustandStore asal). Class Tailwind sama persis dengan asalnya — **jangan redesign**. |
| CSS | `src/app/globals.css` asal (1384 baris, Tailwind v4 `@import "tailwindcss"`) dipakai utuh di `src/assets/globals.css`, di-import dari `src/main.js`. Token brand orange `#e56a4a`, dark variant `@custom-variant dark (&:where(.dark, *))` dipertahankan. |
| Tray/CLI | `cli/` disalin apa adanya, **bukan target porting** awal. Hanya `cli/src/cli/api/client.js` yang perlu tahu port 20228 kalau CLI dipakai untuk 9road. |

## Database harus sama (wajib, bukan preferensi)

Tujuan: satu file DB bisa dipakai bergantian oleh 9router asal dan 9road.
Sumber kebenaran tunggal: `src/lib/db/schema.js` asal (`SCHEMA_VERSION = 2`).

Aturan keras untuk Agent A (dan siapa pun yang menyentuh `src/lib/db/`):

1. **Nama tabel, nama kolom, tipe, dan index persis sama** dengan `TABLES` di `schema.js`:
   `_meta`, `settings`, `providerConnections`, `providerNodes`, `proxyPools`,
   `apiKeys`, `combos`, `kv`, `usageHistory`, `usageDaily`, `requestDetails`.
   Jangan snake_case-kan kolom (`providerConnections`, `authType`, `createdAt`,
   `isActive` tetap camelCase — itu nama kolom SQLite-nya, bukan gaya Rust).
   Index sama: `idx_pc_provider`, `idx_pc_provider_active`, `idx_pc_priority`,
   `idx_pn_type`, `idx_pp_active`, `idx_pp_status`, `idx_ak_key`,
   `idx_combo_name`, `idx_kv_scope`, `idx_uh_*`, `idx_rd_*`.
2. **`PRAGMA` sama persis**: `journal_mode=WAL`, `synchronous=NORMAL`,
   `temp_store=MEMORY`, `mmap_size=30000000`, `cache_size=-64000`,
   `foreign_keys=ON`, `busy_timeout=5000`.
3. **`_meta` sama**: `schemaVersion`, `backupSchemaVersion`, `appVersion`,
   `totalRequestsLifetime`. Jangan buat key `_meta` baru dengan arti baru.
4. **Kolom JSON (`data`, `models`, `value`, `tokens`, `meta`) tetap TEXT berisi
   JSON string** dengan key JSON yang sama persis seperti asal
   (`parseJson`/`stringifyJson` di `helpers/jsonCol.js`). Di Rust pakai
   `serde_json::Value` untuk baca/tulis, tapi nama key di dalam JSON tidak berubah.
   Contoh: field token, `email`, `projectId` milik Gemini tetap bernama sama.
5. **Lokasi file sama**: `$DATA_DIR/db/data.sqlite` (default `~/.9router/db/data.sqlite`),
   backup di `$DATA_DIR/db/backups/`, marker `.migrated-from-json` sama.
   Resolusi `DATA_DIR` mengikuti `src/lib/dataDir.js` asal (termasuk fallback
   `~/.9router` bila env tidak bisa ditulis).
6. **Migrasi aditif sama**: `CREATE TABLE IF NOT EXISTS` + tambah kolom yang hilang
   (`syncSchemaFromTables`), bukan `DROP`/rename. Versi migrasi di `migrations/001-initial`
   mengikuti `migrate.js` asal. Legacy file (`db.json`, `usage.json`,
   `disabledModels.json`, `request-details.json`) tetap dibaca sebagai fallback
   import seperti asal, bukan dibuang.
7. **Dilarang**: ORM/entity baru, tabel bantu dengan nama baru, kolom `created_at`
   snake_case, migrasi destruktif ke DB user. Kalau butuh perubahan schema,
   naikkan `SCHEMA_VERSION` di `schema.rs` mengikuti peringatan di kepala `schema.js`
   asal dan kompatibel dua arah (DB lama 9router tetap terbaca versi sebelumnya).

Kriteria verifikasi (wajib dijalankan Agent A):
- Buka salinan `~/.9router/db/data.sqlite` asal dengan binary 9road → semua tabel
  terbaca, `providerConnections` (41 baris di mesin dev ini) utuh.
- Tulis satu connection baru lewat 9road → buka lagi dengan 9router asal → terbaca normal.
- `sqlite3 data.sqlite .schema` sebelum/sesudah 9road jalan harus identik.

## Fase 0 — Scaffold (1 agent, blocker untuk semua)

Belum ada sama sekali di root: tidak ada `Cargo.toml`, `package.json`, `vite.config.*`, `index.html`, `src/main.rs`.

| File | Isi |
|---|---|
| `Cargo.toml` | `axum`, `tokio` (full), `tower-http` (fs, cors), `sqlx` (sqlite, runtime-tokio, tls-rustls), `reqwest` (json, stream), `serde`, `serde_json`, `anyhow`, `tracing` |
| `src/main.rs` | Entry point: init `DATA_DIR`, buka SQLite, `Router` Axum, serve `PORT` (default 20228) |
| `src/proxy.rs` | Router utama: `/api/*` → handler Rust, `/v1/*` → gateway, sisanya → static `dist/` (SPA fallback) |
| `package.json` | `vue`, `vue-router`, `pinia`, `vite`, `@vitejs/plugin-vue`, `tailwindcss` v4, `@tailwindcss/vite` |
| `vite.config.js` | Plugin Vue + Tailwind v4, proxy `/api` dan `/v1` ke `localhost:20228` saat dev |
| `index.html` | Mount `#app`, script `/src/main.js` |
| `src/main.js` | `createApp(App).use(router).use(pinia)`, import `globals.css` |
| `src/assets/globals.css` | Salin utuh `src/app/globals.css` asal |
| `.env.example` | Tambah `PORT=20228` (pertahankan nama variabel asal) |

Verifikasi fase 0: `cargo build` hijau, `bun run build` hijau, buka `http://localhost:20228` → halaman kosong Vue ter-serve dari Axum.

## Fase 1 — Fondasi backend (1 agent, paralel dengan Fase 2 setelah Fase 0)

### Agent A — DB layer (`src/lib/db/**`, 28 file `.rs`)
Ikuti bagian "Database harus sama" di atas secara harfiah — itu kontraknya.
- `schema.rs` → salin `TABLES` + `PRAGMA_SQL` + `buildCreateTableSql` + `SCHEMA_VERSION`
  dari `schema.js` asal, termasuk nama index dan urutan kolom.
- `paths.rs` → port `paths.js` + `dataDir.js` asal: `DATA_DIR` env else `~/.9router/`,
  buat `db/` dan `db/backups/`, definisikan `LEGACY_FILES` yang sama.
- `driver.rs`/`index.rs` → satu pool SQLx menggantikan rantai adapter
  (`bun:sqlite` → better-sqlite3 → node:sqlite → sql.js) yang tidak relevan di Rust.
  API publik barrel-nya tetap sama nama fungsinya dengan `db/index.js` asal
  (`getProviderConnections`, `createProviderConnection`, dst.) supaya kode pemanggil
  diporting tanpa ubah nama.
- `repos/*` → CRUD per entitas, satu file per repo seperti asal
  (`connectionsRepo.rs`, `nodesRepo.rs`, `proxyPoolsRepo.rs`, `apiKeysRepo.rs`,
  `combosRepo.rs`, `aliasRepo.rs`, `pricingRepo.rs`, `settingsRepo.rs`, `usageRepo.rs`,
  `disabledModelsRepo.rs`, `requestDetailsRepo.rs`).
  Body SQL dan nama kolom mengikuti repo JS asalnya.
- `migrate.rs` + `migrations/001-initial.rs` → port `migrate.js` asal:
  bootstrap `_meta`, backup bila `schemaVersion` lebih rendah, sync aditif,
  import legacy JSON dengan marker `.migrated-from-json`.
- `helpers/jsonCol.rs` → port `parseJson`/`stringifyJson` (fallback `null` bila gagal).
- **Kriteria selesai:** tiga uji di bagian "Database harus sama" lolos
  (buka DB lama, tulis lalu baca balik dengan 9router asal, `.schema` identik).

### Agent B — Auth dashboard (`src/lib/auth/**`, 5 file `.rs` + `src/app/api/auth/**`)
- `dashboardSession.rs` mental model dari `dashboardSession.js`: JWT cookie dari `JWT_SECRET`.
- `loginLimiter.rs`, `oidc.rs`, `saml.rs`, `trustedPeer.rs` → port bertahap, mulai dari login password.
- Route `/api/auth/*` di Axum: `login`, `logout`, `status`, `reset-password`, lalu OIDC/SAML.
- **Kriteria selesai:** login dengan `INITIAL_PASSWORD`, cookie terpasang, `/api/auth/status` balas sesuai.

## Fase 2 — Frontend shell (1 agent, paralel dengan Agent A/B)

### Agent C — Shell Vue + Tailwind (`src/app/layout.vue`, `src/main.js`, router)
- Ambil `globals.css` asal utuh, pastikan class brand (`bg-brand-600`, `text-brand-700`, dll.) jalan.
- Router Vue meniru struktur Next asal: `/` (landing), `/login`, `/dashboard/*`.
- Layout dashboard (`src/app/(dashboard)/layout.vue`) + komponen dasar `src/shared/components/`:
  `Button`, `Card`, `Badge`, `Input`, `Modal`, `Drawer`, `Header`, `Sidebar`, `Footer`.
- Pinia store di `src/store/**` mengganti Zustand asal (`userStore`, `themeStore`, `settingsStore`, `providerStore`).
- **Kriteria selesai:** landing + login + layout dashboard tampil dengan CSS asal, navigasi jalan.

## Fase 3 — Gateway inti (1 agent, inti produk)

### Agent D — `src/app/api/v1/**` + `src/sse/**` + `open-sse/handlers/**`
Urutan pengerjaan (MVP dulu):
1. `GET /v1/models` — baca registry, balas list OpenAI-compatible.
2. `POST /v1/chat/completions` — executor default (OpenAI-compatible) saja dulu.
3. Streaming SSE diteruskan (`reqwest` stream → Axum `Body`), bukan di-buffer.
4. Auth API key: cek header `Authorization: Bearer sk_9router...` terhadap tabel `apiKeys`.
5. `POST /v1/messages` (Claude format) + `POST /v1/responses` — setelah chat jalan.
6. `/v1beta/models` — Gemini-compatible, belakangan.

**Kriteria selesai:** `curl localhost:20228/v1/models` balas JSON, satu chat completion
ke provider OpenAI-compatible (API key manual) tembus dengan streaming.

## Fase 4 — Provider engine (1 agent, paralel dengan Agent D setelah kontrak executor dikunci)

### Agent E — `open-sse/**` (537 file `.rs`)
- `providers/registry/**` → satu file per provider, data dipindah dari registry JS asal.
  `providers/registry/index.rs` adalah daftar statis (hasil generate, jangan edit manual —
  sama seperti asalnya `index.js` auto-generated).
- `executors/**` → mulai dari `default.rs` (OpenAI-compatible). Executor khusus
  (kiro EventStream, cursor protobuf) **belakangan**, jangan blokir MVP.
- `translator/**` → pivot OpenAI; translator self-register. File baru wajib di-import di
  `translator/index.rs` atau tidak jalan (aturan sama seperti asal).
- `handlers/chatCore/**` → deteksi format, translate, dispatch, retry/refresh.
- **Kriteria selesai:** satu executor non-default jalan end-to-end lewat `/v1/chat/completions`.

## Fase 5 — OAuth provider (1 agent, paralel)

### Agent F — `src/lib/oauth/**` (61 file `.rs`)
- `providers/*` + `services/*` + `constants/oauth.rs`: registry OAuth asal dipindah apa adanya.
- Urutan bukti (pola sudah dikenal): `gemini-cli` (authorization_code),
  `opencode-console` (device_code), `kiro` (device_code + AWS SSO OIDC register client).
- Token disimpan ke `providerConnections.data` (JSON) — format sama dengan 9router asal.
- Route: `src/app/api/oauth/[provider]/[action]/route.vue` (stub) → handler Axum nyata di `src/proxy.rs`.
- **Kriteria selesai:** 3 provider di atas bisa login dari dashboard, token tersimpan, refresh jalan.

## Fase 6 — Dashboard feature (agent per area, paralel satu sama lain)

Tiap area = satu folder `src/app/(dashboard)/dashboard/<area>/` + API pendampingnya.
Agent tidak boleh sentuh area lain.

| Agent | Area UI | API pendamping |
|---|---|---|
| G | `dashboard/page.vue` (overview) + `usage/` | `src/app/api/usage/**`, `src/lib/db/repos/usageRepo.rs` |
| H | `providers/` (list, detail, new) | `src/app/api/providers/**`, `provider-nodes/**`, `models/**` |
| I | `combos/`, `endpoint/`, `profile/`, `settings/pricing/` | `src/app/api/combos/**`, `keys/**`, `settings/**` |
| J | `cli-tools/`, `mitm/`, `basic-chat/` | `src/app/api/cli-tools/**` (28 route — kerjakan yang dipakai user duluan) |
| K | `quota/`, `token-saver/`, `translator/`, `console-log/`, `pxpipe/`, `proxy-pools/`, `media-providers/`, `skills/` | `src/app/api/quota`→`usage`, `translator/**`, `tunnel/**`, `headroom/**` |

Route API yang belum di-port balas `501` dengan pesan jelas — bukan halaman kosong.

## Fase 7 — Pelengkap (setelah MVP jalan)

- `src/lib/tunnel/**` (cloudflare + tailscale), `src/lib/headroom/**`, `src/lib/pxpipe/**`,
  `src/lib/mcp/**`, `src/lib/updater/**` — port per modul, urutan dari yang paling sering dipakai.
- `src/mitm/**` — MITM mode, terakhir. Butuh spawn proses terpisah seperti asalnya.
- `tests/**` — port test dari `*.test.js` asal (520 file). Mulai dari test translator + registry,
  bukan semua sekaligus. Baseline: suite asal ~938 pass / ~64 fail, jangan ditargetkan hijau semua.
- `scripts/**`, `Dockerfile`, `docker-compose.yml`, `start.sh` — sesuaikan terakhir ke Rust + Bun build.
- `cli/**` — tetap JS, hanya sesuaikan port/env ke 20228 bila dipakai untuk 9road.

## Urutan eksekusi untuk AI agent paralel

```
Fase 0 (1 agent) ──┬─▶ Fase 1A DB        ──┐
                   ├─▶ Fase 1B Auth       ──┼─▶ Fase 3 Gateway ─▶ Fase 4 Provider
                   ├─▶ Fase 2 Frontend    ──┘                        │
                   └─▶ Fase 5 OAuth (bisa mulai setelah Fase 1A)     ▼
                                              Fase 6 Dashboard (5 agent paralel)
                                              Fase 7 Pelengkap
```

| Blok | Agent | Mulai setelah | File owner |
|---|---|---|---|
| 0 | Scaffold | — | root (`Cargo.toml`, `package.json`, `vite.config.*`, `index.html`, `src/main.rs`, `src/proxy.rs`, `src/main.js`) |
| 1A | DB | Fase 0 | `src/lib/db/**` |
| 1B | Auth | Fase 0 | `src/lib/auth/**`, `src/app/api/auth/**` |
| 2 | Frontend shell | Fase 0 | `src/app/layout.vue`, `src/app/(dashboard)/layout.vue`, `src/app/page.vue`, `src/app/login/page.vue`, `src/shared/components/**`, `src/store/**`, `src/assets/globals.css` |
| 3 | Gateway | 1A + 1B nameonly (auth API key butuh `apiKeysRepo`) | `src/app/api/v1/**`, `src/sse/**`, `open-sse/handlers/**` |
| 4 | Provider engine | Fase 3 kontrak executor | `open-sse/**` selain `handlers/` |
| 5 | OAuth | 1A | `src/lib/oauth/**`, `src/app/api/oauth/**` |
| 6G–K | Dashboard feature | Fase 2 + API terkait | per area (tabel di atas) |
| 7 | Pelengkap | MVP jalan | `src/lib/tunnel/**`, `headroom/**`, `pxpipe/**`, `mcp/**`, `updater/**`, `src/mitm/**`, `tests/**` |

## Pola eksekusi batch (dipakai sejak batch 2, diputuskan user)

Penyebab berat sebelumnya bukan branch (objek `.git` dibagi satu repo), tapi
folder `target/` build yang terduplikasi per worktree (0,4-2,0G tiap worktree).
Pola sekarang:

- **Satu worktree + satu branch per worker, tetap.** Folder owner tidak berubah,
  tidak ada tabrakan file, commit/push per worker tetap.
- **Satu `CARGO_TARGET_DIR` bersama** untuk semua worktree batch (mis.
  `/data/tmp/opencode/9road-target`). Worker tidak menjalankan `cargo` tanpa
  env itu. Build antar-worker antre di lock cargo, tapi `target/` hanya satu
  (~1,5G) dan artefak dep dibagi. Konsekuensi yang wajib diingat worker:
  dilarang `cargo clean` (akan menghapus target bersama worker lain), dilarang
  membunuh proses cargo worker lain.
- **Satu reviewer besar per batch**, bukan reviewer per worker. Setelah semua
  worker batch selesai, satu reviewer memeriksa semua diff branch batch
  terhadap folder owner + JS asal, lalu koordinator merge dan wiring tree-root
  (`src/main.rs`) sekali di `main`.
- **Worktree langsung dihapus Orca setelah merge** (`orca worktree rm --force`),
  branch dipertahankan. Worktree batch yang sudah merged tetapi belum dihapus
  adalah kebocoran storage utama — hapus segera setelah integrasi.
- Batch yang sedang berjalan saat pola ini ditulis (batch 2) tidak diubah di
  tengah jalan; pola diterapkan dari batch berikutnya.

## Aturan main untuk semua agent

- **Jangan edit folder milik agent lain.** Kalau butuh perubahan di luar owner,
  tulis sebagai catatan di PR/commit message, jangan diam-diam edit.
- **Kontrak bersama hanya di Fase 0** (`src/proxy.rs` router + `src/main.rs` app state).
  Setelah Fase 0 selesai, perubahan signature `AppState` butuh koordinasi semua agent.
- **Verifikasi tiap blok:** `cargo build` + `bun run build` hijau sebelum lapor selesai.
  `/v1/*` wajib streaming, jangan buffer penuh.
- **Keamanan dulu:** auth, penyimpanan token, header `X-Forwarded-For`, SSRF (`region`
  Kiro divalidasi dengan pola `^[a-z]{2}-[a-z]+-\d{1,2}$` seperti asal). `custom-server.js`
  asal melakukan itu — port perilakunya ke middleware Axum, jangan dihilangkan.
- **Jangan redesign UI.** Ambil class Tailwind + `globals.css` dari 9router apa adanya.
- **Porting 1:1, bukan rewrite.** Setiap file Rust/Vue merujuk file asal yang sama
  (komentar `//! port dari 9router ...` pada stub dipertahankan sampai terisi).
  Nama fungsi, nama kolom DB, nama key JSON, dan urutan langkah logika mengikuti asal.
  Beda hanya yang dipaksa bahasa. Kalau menemukan bug di kode asal, port apa adanya
  dulu dan catat — jangan diam-diam "diperbaiki" jadi struktur baru.
- **Database sama persis** (bagian "Database harus sama"). Satu file DB dipakai
  bergantian oleh 9router asal dan 9road.
- **Port 20228 di mana-mana di kode baru.** File hasil salinan (README, `.env.example`
  lama) masih menyebut 20128 — yang aktif adalah `PORT` env + default di `src/main.rs`
  = 20228. Jangan ubah README asal demi konsistensi palsu.

## Yang sengaja tidak dikerjakan sekarang

- `gitbook/` — sengaja tidak di-mirror (Next.js terpisah, bukan bagian app).
- `cli/` tray di Rust — tetap JS apa adanya.
- WASM — ditolak, lihat `TECH_STACK.md`.
- Service Bun terpisah untuk auth — ditolak, auth di Rust via `reqwest`.
