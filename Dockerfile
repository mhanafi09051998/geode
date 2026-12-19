FROM rust:1-bookworm AS builder
WORKDIR /app
RUN rustup target add wasm32-unknown-unknown \
 && cargo install --locked wasm-bindgen-cli --version 0.2.130
COPY Cargo.toml Cargo.lock LICENSE ./
COPY crates ./crates
COPY web/static ./web/static
COPY scripts ./scripts
RUN sh scripts/build-web.sh \
 && cargo build -p geode-server --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/geode-server /usr/local/bin/geode-server
COPY --from=builder /app/web/dist /app/web/dist
ENV GEODE_BIND=0.0.0.0:8080 \
    GEODE_DATA_DIR=/data \
    GEODE_STATIC_DIR=/app/web/dist
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1
CMD ["geode-server"]
