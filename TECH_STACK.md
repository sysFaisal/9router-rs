# 9road — Tech Stack (FIXED)

> 9router versi Rust. Struktur folder dan nama file **1:1** dengan repo asal
> `9router` (Next.js + JS). Repo ini bukan fork — hasil port bertahap
> folder-per-folder, bukan sekali jalan.

| Layer   | Pilihan (fixed)                                             | Catatan                                                                 |
|---------|-------------------------------------------------------------|-------------------------------------------------------------------------|
| Backend | **Rust + Axum** (`axum`, `tokio`, `tower-http`)             | Satu binary `9road`. Tidak ada Node/Next di runtime.                    |
| DB      | **SQLite via SQLx** (`sqlx` + feature `sqlite`, `runtime-tokio`) | Schema mengikuti `src/lib/db/schema.js` (`SCHEMA_VERSION = 2`, 9 tabel). |
| HTTP client | `reqwest` (JSON + JSON-S | Dipakai OAuth provider dan proxy upstream. Streaming SSE diteruskan apa adanya. |
| Frontend| **Vue 3 + Vite** (`vue`, `vue-router`, `pinia`)             | Komponen `.vue` di lokasi 1:1 dengan komponen React asal di `src/app/`. |
| Bun JS  | **Toolchain dev frontend saja** (`bun install`, `bun run build`) | Bun **bukan** dependency runtime. Binary Rust tidak butuh Bun/Node sama sekali. Hasil build Vue (`dist/`) di-embed Axum atau disajikan statis. |
| Auth provider | Rust (`reqwest`) mengikuti `src/lib/oauth/` asal     | Gemini = `authorization_code`, OpenCode Console & Kiro = `device_code` (Kiro pakai AWS SSO OIDC + registrasi client). Tidak ada service Bun terpisah. |
| WASM    | **Ditolak**                                                 | Dashboard ini form/tabel/chart/modal. Vue menang di ekosistem komponen dan kecepatan porting dari React. WASM hanya layak kalau ada komputasi berat di browser — belum ada kasusnya. |

## Aturan porting 1:1

- Nama file mengikuti file asal: `foo.js` (backend) → `foo.rs`, `Foo.js` (komponen React) → `Foo.vue`.
- JS backend tidak dipakai lagi; stub `.rs` berisi placeholder sampai diisi per modul.
- `route.js` asal → `route.vue` placeholder; route Axum yang nyata didaftarkan di `src/proxy.rs` (dan dibuat bertahap mengikuti `src/app/api/` asal).
- File non-kode (`public/i18n/literals/*.json`, gambar, `LICENSE`, `Dockerfile`, `.env.example`, dll.) disalin apa adanya.
- Yang **dibuang** dari porting: config Next.js (`next.config.mjs`, `postcss.config.mjs`, `jsconfig.json`, `eslint.config.mjs`), `package.json` root lama, `.nvmrc`, dan folder `gitbook/` (Next.js terpisah, bukan bagian app).

## Menjalankan

```bash
# Frontend (dev) — Bun hanya untuk ini:
bun install
bun run dev        # Vite, port 5173

# Backend:
mise exec -- cargo run --release   # Axum, port 20228

# Build production frontend:
bun run build      # -> dist/, disajikan Axum
```

Env mengikuti `.env.example` asal (`PORT`, `DATA_DIR`, `JWT_SECRET`,
`INITIAL_PASSWORD`, `API_KEY_SECRET`). DB SQLite di `$DATA_DIR/db/data.sqlite`.
