# Docker

Jalankan 9router-rs dalam container. Image dibangun dari source repo ini
(multi-stage: Node build Vue -> Rust build binary -> Debian slim).
Belum ada image publik `9router-rs` — build sendiri dulu.

## Quick start

```bash
docker build -t 9router-rs .
docker run -d --name 9router-rs -p 20228:20228 \
  -v 9router-rs-data:/app/data -e DATA_DIR=/app/data 9router-rs
```

Buka <http://localhost:20228>. Atau pakai compose yang sudah ada
(termasuk sidecar Headroom opsional):

```bash
cp .env.example .env        # sesuaikan JWT_SECRET + INITIAL_PASSWORD
docker compose up -d --build
```

## Data

- `DATA_DIR=/app/data` di dalam container, dipetakan ke volume `9router-rs-data`.
- Di host: volume Docker `9router-rs-data`; di container: `/app/data/db/data.sqlite`.
- Tanpa `DATA_DIR`, app fallback ke `~/.9router-rs` (di container sudah di-link ke `/app/data-home`).
- Jangan mount folder `~/.9router` host kecuali memang ingin memakai DB 9Router lama
  (skema sama persis, jadi bisa). 9router-rs tidak membaca `~/.9router` secara otomatis.

## Mengelola container

```bash
docker logs -f 9router-rs
docker restart 9router-rs
docker stop 9router-rs && docker rm 9router-rs
```

## Env penting

| Variabel | Default (Dockerfile) | Keterangan |
|---|---|---|
| `PORT` | `20228` | Port listen di dalam container. |
| `HOSTNAME` | `0.0.0.0` | Bind semua interface. |
| `DATA_DIR` | `/app/data` | Folder database. |
| `HOME` | `/home/appuser` | Home user `appuser` (uid 1000). |

Variabel lain (`JWT_SECRET`, `INITIAL_PASSWORD`, headroom, proxy, dll.) baca `.env.example`.

## Sidecar Headroom (opsional)

Image 9router-rs tidak membundel Python/Headroom. `docker-compose.yml` sudah menyediakan
service `headroom` terpisah di `http://headroom:8787`. Di dashboard:
`Endpoint -> Token Saver -> Headroom`, aktifkan, lalu pastikan URL-nya
`http://headroom:8787`. Bila Headroom jalan di host, pakai
`http://host.docker.internal:8787` dan tambahkan host-gateway di Linux.

## Isi Dockerfile

1. **vue-builder** (`node:22.23.4-alpine`): `npm install` + `npm run build` -> `vue-dist/`.
2. **rust-builder** (`rust:1.98-bookworm`): install `cmake ninja-build perl clang libclang-dev`
   (butuh `btls-sys`/wreq), lalu `cargo build --release --locked --bin 9router-rs`.
3. **runner** (`debian:bookworm-slim`): install `ca-certificates ffmpeg`, user `appuser`,
   copy binary ke `/usr/local/bin/9router-rs` dan `vue-dist` ke `/app/vue-dist`.

Argumen build: `RUST_IMAGE`, `NODE_IMAGE`, `DEBIAN_IMAGE`, `NPM_REGISTRY`, `APP_VERSION`.
Mirror regional bisa disuplai, mis. `--build-arg NPM_REGISTRY=https://registry.npmmirror.com/`.

## Publish image

Workflow: `.github/workflows/docker-publish.yml`. Deskripsi rilis lama yang menyebut
`decolua/9router`, npm, dan `scripts/release.js` adalah milik upstream 9Router —
**tidak berlaku** untuk repo ini. Repo ini belum punya registry Docker yang
dikonfigurasi; update workflow `.github/workflows/docker-publish.yml` sebelum
mencoba publish. Verifikasi lokal cukup: `docker build` hijau, container sehat,
`curl http://localhost:20228/api/health` balas JSON.
