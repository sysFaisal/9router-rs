# 9road — Alpine ARM64 (aarch64-musl), binary statis
# Build: docker build -t 9road -f Dockerfile . (dari folder dist/alpine-arm64)
# Binary sudah fully static (musl) + stripped — cukup scratch image.
FROM scratch
COPY 9road /usr/local/bin/9road
ENV PORT=20228 DATA_DIR=/data RUST_MIN_STACK=8388608
VOLUME /data
EXPOSE 20228
ENTRYPOINT ["/usr/local/bin/9road"]
