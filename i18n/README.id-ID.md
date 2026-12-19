# 9router-rs

> Dokumentasi lengkap ada di [README utama](../README.md). Halaman ini ringkasan singkat saja.

9router-rs adalah port Rust + Vue dari [9Router](https://github.com/decolua/9router):
gateway AI lokal dengan satu endpoint OpenAI-compatible
(`http://localhost:20228/v1`), routing ke 40+ provider upstream, fallback otomatis
antar model dan akun, hemat token lewat RTK, dan dashboard Vue untuk mengaturnya.

## Quick start

```bash
cp .env.example .env        # ganti JWT_SECRET dan INITIAL_PASSWORD
npm install                 # hanya untuk build frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # binary Rust (Vue ter-embed)
./target/release/9router-rs      # port 20228
```

Atau pakai Docker: `docker build -t 9router-rs .` — lihat [DOCKER.md](../DOCKER.md).

## Ringkasnya

- Backend: Rust + Axum; DB: SQLite (SQLx), data dir default `~/.9router-rs`.
- Frontend: Vue 3 + Vite, hasil build di-embed ke binary lewat `rust-embed`.
- Arsitektur dan pengembangan: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) dan [CLAUDE.md](../CLAUDE.md).
