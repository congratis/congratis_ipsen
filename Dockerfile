FROM node:20-bookworm-slim AS node

FROM rust:1-bookworm AS builder
COPY --from=node /usr/local/ /usr/local/
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler && rm -rf /var/lib/apt/lists/*
RUN node --version && npm --version
RUN rustup target add wasm32-unknown-unknown
WORKDIR /app
COPY Cargo.toml ./
COPY Cargo.lock ./
COPY crates ./crates
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --bins --locked
COPY frontend ./frontend
COPY web ./web
WORKDIR /app/web
RUN npm ci --no-audit --no-fund --fetch-retries=5 --fetch-timeout=300000 --fetch-retry-mintimeout=20000 --fetch-retry-maxtimeout=120000 \
    && npm run build \
    && cp index.html dist/index.html \
    && cp favicon.svg dist/favicon.svg \
    && cp apple-touch-icon.png dist/apple-touch-icon.png \
    && cp ../frontend/christmas-tree.webp dist/christmas-tree.webp \
    && npm run finalize:assets

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/christmas-greetings /usr/local/bin/christmas-greetings
COPY --from=builder /app/target/release/generate-tokens /usr/local/bin/generate-tokens
COPY --from=builder /app/target/release/postgres-migrate /usr/local/bin/postgres-migrate
COPY --from=builder /app/target/release/postgres-probe /usr/local/bin/postgres-probe
COPY --from=builder /app/target/release/hash-admin-password /usr/local/bin/hash-admin-password
COPY frontend ./frontend
COPY --from=builder /app/web/dist ./frontend
ENV HOST=0.0.0.0 PORT=8080 RUST_LOG=info
EXPOSE 8080
CMD ["christmas-greetings"]
