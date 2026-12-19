# 9router-rs — Tech Stack

9router-rs adalah port Rust + Vue dari 9Router (aslinya Next.js + JavaScript).
Struktur folder dan nama file 1:1 dengan repo asal `9router`.
Hasilnya bukan fork yang jalan berdampingan — ini port bertahap folder-per-folder.

| Layer | Pilihan (tetap) | Catatan |
|---|---|---|
| Backend | **Rust + Axum** (`axum`, `tokio`, `tower-http`) | Satu binary `9router-rs` (package `router9-rs`). Tidak ada Node/Next di runtime. |
| DB | **SQLite via SQLx** (`sqlx` feature `sqlite`, `runtime-tokio`) | Schema v2, 11 tabel, mengikuti `src/lib/db/schema.rs`. File: `$DATA_DIR/db/data.sqlite`. |
| HTTP client | `reqwest` + `wreq` | OAuth provider dan proxy upstream. Streaming SSE diteruskan apa adanya, tidak di-buffer. |
| Frontend | **Vue 3 + Vite** (`vue`, `vue-router`, `pinia`, Tailwind CSS v4) | SFC `.vue` di lokasi 1:1 dengan komponen React asal di `src/app/`. Build output: `vue-dist/`. |
| Embed frontend | `rust-embed` (`src/embedded_frontend.rs`) | `vue-dist/` ditanam ke binary saat build release; debug membaca dari disk. Binary jadi mandiri. |
| Toolchain frontend | **npm** (`npm install`, `npm run build`, `npm run dev`) | Node hanya untuk build/dev frontend. Binary Rust tidak butuh Node sama sekali. Bun bukan toolchain proyek ini. |
| CLI launcher | **Rust** (`cli/`, package `router9-rs-cli`, binary `9router-rs`) | Mencari binary server, teruskan `--port`/`--host`/`DATA_DIR`, tunggu HTTP siap, buka dashboard. |
| Auth provider | Rust (`reqwest`) mengikuti `src/lib/oauth/` asal | Gemini = `authorization_code`, OpenCode Console & Kiro = `device_code` (Kiro pakai AWS SSO OIDC + registrasi client). Tidak ada service terpisah. |
| WASM | **Ditolak** | Dashboard ini form/tabel/chart/modal. Vue menang di ekosistem komponen dan kecepatan porting dari React. WASM hanya layak bila ada komputasi berat di browser — belum ada kasusnya. |

## Aturan porting 1:1

- Nama file mengikuti file asal: `foo.js` (backend) -> `foo.rs`,
  `Foo.js` (komponen React) -> `Foo.vue`. JS frontend yang masih ada
  (`src/main.js`, router, constants, komponen `index.js`) adalah bagian Vue app, bukan backend lama.
- `open-sse/` sudah penuh Rust (tidak ada `.js` tersisa); backend `src/` mayoritas `.rs`.
- File `route.js` asal menjadi handler Rust yang didaftarkan di `src/proxy.rs`
  (router utama), bukan file route framework. Route yang belum terdaftar:
  `/api/*` -> JSON 404, `/v1/{*path}` -> JSON 501.
- File non-kode (gambar, `LICENSE`, `.env.example`, dll.) disalin apa adanya.
- Yang dibuang dari porting: config Next.js (`next.config.mjs`, `postcss.config.mjs`,
  `jsconfig.json`, `eslint.config.mjs`), `package.json` root lama, `.nvmrc`,
  dan folder `gitbook/` (Next.js terpisah, bukan bagian app).

## Menjalankan

```bash
# Frontend build (sekali, untuk embed):
npm install
npm run build        # -> vue-dist/

# Backend:
cargo build --release
./target/release/9router-rs    # port 20228, dashboard Vue ter-embed

# Mode pengembangan frontend:
npm run dev          # Vite port 5173, proxy /api dan /v1 ke localhost:20228
cargo run            # backend Axum port 20228 (debug: baca vue-dist dari disk)
```

Env mengikuti `.env.example` (`PORT`, `DATA_DIR`, `JWT_SECRET`,
`INITIAL_PASSWORD`, `API_KEY_SECRET`). DB SQLite di `$DATA_DIR/db/data.sqlite`,
default `~/.9router-rs`. 9router-rs **tidak** membaca `~/.9router` secara otomatis —
arahkan `DATA_DIR` ke folder data 9Router bila ingin memakai DB lama
(skema dan format JSON dipertahankan persis; detail aturan di `PLAN.md`).
