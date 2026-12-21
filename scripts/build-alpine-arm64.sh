#!/usr/bin/env bash
# Build aarch64 (ARM64) Alpine Linux / musl release binary.
#
# Toolchain: musl.cc aarch64-linux-musl cross GCC, kept inside the project at
# .toolchains/ (gitignored). Re-downloaded automatically when missing.
# Output: target/aarch64-unknown-linux-musl/release/9router-rs
#         plus a copy at target/release/9router-rs-aarch64-musl
#
# Usage: scripts/build-alpine-arm64.sh [extra cargo args, e.g. --bin 9router-rs]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TC_DIR="$ROOT/.toolchains/aarch64-linux-musl-cross"
TC_TGZ="$ROOT/.toolchains/aarch64-linux-musl-cross.tgz"
TARGET="aarch64-unknown-linux-musl"

if [ ! -x "$TC_DIR/bin/aarch64-linux-musl-gcc" ]; then
  echo "toolchain missing, downloading musl.cc aarch64 cross GCC -> .toolchains/"
  mkdir -p "$ROOT/.toolchains"
  curl -fSL --retry 3 -o "$TC_TGZ" https://musl.cc/aarch64-linux-musl-cross.tgz
  tar -xzf "$TC_TGZ" -C "$ROOT/.toolchains"
  rm -f "$TC_TGZ"
fi

export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="$TC_DIR/bin/aarch64-linux-musl-gcc"
export CC_aarch64_unknown_linux_musl="$TC_DIR/bin/aarch64-linux-musl-gcc"
export AR_aarch64_unknown_linux_musl="$TC_DIR/bin/aarch64-linux-musl-ar"
# wreq -> btls-sys builds BoringSSL and generates bindings with bindgen
# (libclang). Without a sysroot it picks the host glibc headers and dies with
# "__float128 is not supported on this target". Point it at the musl sysroot.
export BORING_BSSL_SYSROOT="$TC_DIR/aarch64-linux-musl"

cd "$ROOT"
PROFILE="${PROFILE:-release}"
# Cross builds are usually one-shot (build once, ship the binary): incremental
# off by default for the fastest first build and no session dirs. Use
# CARGO_INCREMENTAL=1 when iterating with repeated cross builds.
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
cargo build --profile "$PROFILE" --target "$TARGET" "$@"

mkdir -p "$ROOT/target/release"
cp "$ROOT/target/$TARGET/$PROFILE/9router-rs" "$ROOT/target/release/9router-rs-aarch64-musl"
echo "built: target/release/9router-rs-aarch64-musl (profile=$PROFILE)"

# Keep incremental session dirs from piling up (no-op if the helper is absent).
if command -v prune-incremental >/dev/null 2>&1; then
  KEEP="${KEEP:-2}" prune-incremental "$ROOT/target" >/dev/null 2>&1 || true
fi
