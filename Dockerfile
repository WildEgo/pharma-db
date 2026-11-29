# syntax=docker/dockerfile:1

# ---- build ------------------------------------------------------------------
# The compiler always runs on the host architecture. arm64 is built on a native
# arm64 runner, and 32-bit ARM — which has no hosted runner — is cross-compiled
# below with a gcc cross toolchain.
FROM --platform=$BUILDPLATFORM rust:1-slim-bookworm AS builder

ARG TARGETARCH

WORKDIR /build

# The cargo `--target` triple, empty when building natively. Dockerfile
# instructions cannot branch on build args, so it is resolved once here and the
# cargo invocations below read it back.
RUN set -eux; \
    target=""; \
    if [ "$TARGETARCH" = "arm" ]; then \
        target=armv7-unknown-linux-gnueabihf; \
        apt-get update; \
        apt-get install -y --no-install-recommends \
            gcc-arm-linux-gnueabihf libc6-dev-armhf-cross; \
        rm -rf /var/lib/apt/lists/*; \
        rustup target add "$target"; \
    fi; \
    printf '%s' "$target" > /build/rust-target

# Linker and C compiler for the cross-compiled target (sqlite is compiled from
# source by libsqlite3-sys). Ignored when building natively.
ENV CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc \
    CC_armv7_unknown_linux_gnueabihf=arm-linux-gnueabihf-gcc \
    AR_armv7_unknown_linux_gnueabihf=arm-linux-gnueabihf-ar

# Build the dependency graph in its own layer so source edits do not rebuild it.
COPY Cargo.toml Cargo.lock ./
RUN set -eux; \
    mkdir -p src; \
    printf 'fn main() {}\n' > src/main.rs; \
    : > src/lib.rs; \
    target="$(cat /build/rust-target)"; \
    if [ -n "$target" ]; then set -- --target "$target"; fi; \
    cargo build --release --locked "$@"

COPY data ./data
COPY src ./src
# COPY preserves the sources' mtimes, which can predate the placeholder build
# above; touch them so cargo does not reuse the placeholder binary.
RUN set -eux; \
    find src -type f -exec touch {} +; \
    target="$(cat /build/rust-target)"; \
    if [ -n "$target" ]; then set -- --target "$target"; fi; \
    cargo build --release --locked "$@"; \
    install -D "target/${target:+$target/}release/pharma-db" /build/pharma-db

# ---- runtime ----------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

ARG TARGETARCH

# ca-certificates: outbound HTTPS / TLS.
# sqlite3: CLI inspections and administration.
# curl: container healthcheck.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl sqlite3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /app app \
    && mkdir -p /data \
    && chown app:app /data

COPY --from=builder /build/pharma-db /usr/local/bin/pharma-db

COPY --chmod=755 docker/ /usr/local/bin/

ENV RUST_LOG=warn,pharma_db=info,tower_http=info
ENV PORT=8083
ENV DATABASE_URL=sqlite:///data/pharma.db?mode=rwc

# The API opens SQLite relative to the working directory or via DATABASE_URL
WORKDIR /data
USER app

EXPOSE 8083

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8083/health > /dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["pharma-db"]
