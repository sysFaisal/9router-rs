# 9router-rs — Alpine ARM64 (aarch64-musl), binary statis
# Build: docker build -t 9router-rs -f Dockerfile . (dari folder dist/alpine-arm64)
# Binary sudah fully static (musl) + stripped — cukup scratch image.
FROM scratch
COPY 9router-rs /usr/local/bin/9router-rs
ENV PORT=20228 DATA_DIR=/data RUST_MIN_STACK=8388608
VOLUME /data
EXPOSE 20228
ENTRYPOINT ["/usr/local/bin/9router-rs"]
