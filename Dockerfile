# --- Stage 1: build the Rust backend -------------------------------------
FROM rust:1 AS backend
WORKDIR /build/backend
COPY backend/ .
RUN cargo build --release

# --- Stage 2: build the Zola frontend ------------------------------------
# The zola image is scratch-based (no shell), so borrow just the binary into
# a debian base to run the build.
FROM ghcr.io/getzola/zola:v0.23.6 AS zola-bin

FROM debian:bookworm-slim AS frontend
# zola constructs a TLS client at startup, which needs system CA certificates.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=zola-bin /zola /usr/local/bin/zola
WORKDIR /build/frontend
COPY frontend/ .
RUN zola build

# --- Stage 3: minimal runtime --------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 koku \
    && mkdir -p /data \
    && chown koku:koku /data
WORKDIR /app
COPY --from=backend /build/backend/target/release/koku /app/koku
COPY --from=frontend /build/frontend/public /app/public
ENV KOKU_DB=/data/koku.sqlite3 \
    KOKU_STATIC_DIR=/app/public \
    KOKU_PORT=8000
USER koku
VOLUME /data
EXPOSE 8000
ENTRYPOINT ["/app/koku"]
