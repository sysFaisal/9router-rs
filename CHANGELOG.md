# Changelog 9router-rs

Catatan perubahan singkat. Versi root (`Cargo.toml`) dan `cli/` (`cli/Cargo.toml`)
diverisikan terpisah tetapi saat ini sama: **0.5.123**.
Frontend di `package.json` memakai versinya sendiri (0.1.0).

## Belum dirilis

- Dokumentasi ditulis ulang untuk 9router-rs: Rust + Axum di backend, Vue 3 di frontend,
  SQLite via SQLx, dan `vue-dist/` ter-embed lewat `rust-embed`.
  README utama, arsitektur, panduan agent, Docker, test, skills, dan CLI diperbarui
  agar sesuai dengan kode saat ini (port 20228, data dir default `~/.9router-rs`).

## 0.5.123 (versi saat ini)

- Backend Rust/Axum di `src/` + `open-sse/`: gateway `/v1/*`, management API `/api/*`,
  translator pivot OpenAI, executor per provider, fallback combo dan akun,
  RTK token saver (fail-open).
- Frontend Vue 3 + Vite + Pinia + Tailwind di `src/app/`; hasil build `vue-dist/`
  disajikan dari binary Rust.
- Database SQLite (SQLx) schema v2 di `$DATA_DIR/db/data.sqlite`, migrasi aditif.
- CLI launcher Rust di `cli/` (`connect`, `show`, `xai video` tanpa server lokal).

## Riwayat warisan

Repo ini adalah port 1:1 dari 9Router (Next.js + JavaScript). Logika provider,
format pesan, dan fitur yang dibawa dari sana dicatat lewat kode dan test di repo
ini. Untuk riwayat rilis upstream sebelumnya, lihat changelog 9Router asal —
jangan baca entri lama di file ini sebagai rilis 9router-rs.
