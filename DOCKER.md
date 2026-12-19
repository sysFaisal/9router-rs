# Docker

Run 9router-rs in a container. The image builds from this repo's source
(multi-stage: Node builds Vue → Rust builds the binary → Debian slim).
There is no published `9router-rs` image yet — build it yourself.

## Quick start

```bash
docker build -t 9router-rs .
docker run -d --name 9router-rs -p 20228:20228 \
  -v 9router-rs-data:/app/data -e DATA_DIR=/app/data 9router-rs
```

Open <http://localhost:20228>. Or use the bundled compose file
(includes an optional Headroom sidecar):

```bash
cp .env.example .env        # set JWT_SECRET + INITIAL_PASSWORD
docker compose up -d --build
```

## Data

- `DATA_DIR=/app/data` inside the container, backed by the `9router-rs-data` volume.
- On the host: Docker volume `9router-rs-data`; in the container: `/app/data/db/data.sqlite`.
- Without `DATA_DIR`, the app falls back to `~/.9router-rs` (in the container
  this is linked to `/app/data-home`).
- Don't mount a host `~/.9router` folder unless you intentionally want to reuse
  an old 9Router database (identical schema, so it works). 9router-rs never
  reads `~/.9router` automatically.

## Managing the container

```bash
docker logs -f 9router-rs
docker restart 9router-rs
docker stop 9router-rs && docker rm 9router-rs
```

## Key env vars

| Variable | Default (Dockerfile) | Purpose |
|---|---|---|
| `PORT` | `20228` | Listen port inside the container. |
| `HOSTNAME` | `0.0.0.0` | Bind all interfaces. |
| `DATA_DIR` | `/app/data` | Database folder. |
| `HOME` | `/home/appuser` | Home of the `appuser` (uid 1000). |

For everything else (`JWT_SECRET`, `INITIAL_PASSWORD`, Headroom, proxy, …)
see `.env.example`.

## Optional Headroom sidecar

The 9router-rs image doesn't bundle Python/Headroom. `docker-compose.yml`
already provides a separate `headroom` service at `http://headroom:8787`.
In the dashboard: `Endpoint → Token Saver → Headroom`, enable it, and make
sure the URL is `http://headroom:8787`. If Headroom runs on the host, use
`http://host.docker.internal:8787` and add the host-gateway on Linux.

## Dockerfile stages

1. **vue-builder** (`node:22.23.4-alpine`): `npm install` + `npm run build` → `vue-dist/`.
2. **rust-builder** (`rust:1.98-bookworm`): installs `cmake ninja-build perl clang
   libclang-dev` (needed by `btls-sys`/wreq), then
   `cargo build --release --locked --bin 9router-rs`.
3. **runner** (`debian:bookworm-slim`): installs `ca-certificates ffmpeg`, creates
   user `appuser`, copies the binary to `/usr/local/bin/9router-rs` and
   `vue-dist` to `/app/vue-dist`.

Build args: `RUST_IMAGE`, `NODE_IMAGE`, `DEBIAN_IMAGE`, `NPM_REGISTRY`, `APP_VERSION`.
Regional mirrors can be supplied, e.g.
`--build-arg NPM_REGISTRY=https://registry.npmmirror.com/`.

## Publishing

The workflow at `.github/workflows/docker-publish.yml` is inherited from upstream
9Router (it publishes `decolua/9router` images and gates on the upstream repo).
It does **not** publish this repo's image as-is — update it (image name, repo
gate, secrets) before attempting a publish. Local verification is enough for now:
`docker build` green, container healthy, and
`curl http://localhost:20228/api/health` returns JSON.
