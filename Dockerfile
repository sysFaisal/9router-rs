# syntax=docker/dockerfile:1.7
ARG RUST_IMAGE=rust:1.98-bookworm
ARG NODE_IMAGE=node:22.23.4-alpine
ARG DEBIAN_IMAGE=debian:bookworm-slim
ARG NPM_REGISTRY=https://registry.npmjs.org/
ARG APP_VERSION=unknown

# --- Vue dashboard (static SPA) ---
FROM ${NODE_IMAGE} AS vue-builder
ARG NPM_REGISTRY
WORKDIR /app
COPY package.json package-lock.json* ./
RUN --mount=type=cache,target=/root/.npm \
    npm install \
      --registry="${NPM_REGISTRY}" \
      --fetch-retries=5 \
      --fetch-retry-factor=2 \
      --fetch-retry-mintimeout=10000 \
      --fetch-timeout=300000
COPY vite.config.js ./
COPY index.html ./
COPY src ./src
COPY public ./public
RUN npm run build

# --- Rust server binary ---
FROM ${RUST_IMAGE} AS rust-builder
ARG APP_VERSION
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY open-sse ./open-sse
COPY tests ./tests
# btls-sys (wreq) builds BoringSSL via CMake and bindgen needs libclang.
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake ninja-build perl clang libclang-dev pkg-config \
 && rm -rf /var/lib/apt/lists/*
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked --bin 9router-rs && \
    cp target/release/9router-rs /tmp/9router-rs

# --- Runtime ---
FROM ${DEBIAN_IMAGE} AS runner
ARG APP_VERSION
WORKDIR /app

LABEL org.opencontainers.image.title="9router-rs" \
      org.opencontainers.image.version="${APP_VERSION}"

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates ffmpeg \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 1000 appuser \
 && mkdir -p /app/data /app/data-home \
 && ln -sf /app/data-home /home/appuser/.9router-rs \
 && chown -R appuser:appuser /app/data /app/data-home /home/appuser

ENV PORT=20228
ENV HOSTNAME=0.0.0.0
ENV DATA_DIR=/app/data
ENV HOME=/home/appuser

COPY --from=rust-builder /tmp/9router-rs /usr/local/bin/9router-rs
COPY --from=vue-builder /app/vue-dist ./vue-dist

USER appuser
EXPOSE 20228
CMD ["/usr/local/bin/9router-rs"]
