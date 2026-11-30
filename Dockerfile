# --- Stage 1: build the Rust backend -------------------------------------
FROM rust:1 AS backend
WORKDIR /build/backend
COPY backend/ .
RUN cargo build --release

# --- Stage 2: build the Zola frontend ------------------------------------
FROM ghcr.io/getzola/zola:v0.23.6 AS frontend
WORKDIR /build/frontend
COPY frontend/ .
RUN zola build

# --- Stage 3: minimal runtime --------------------------------------------
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 koku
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
