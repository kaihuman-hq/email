# Build from repo root: docker build -f deploy/Dockerfile .
FROM node:24.12.0-bookworm-slim AS web
RUN corepack enable
WORKDIR /app/web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1.99.1-slim-bookworm AS server
RUN apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates/ ./crates/
COPY server/ ./server/
# rust-embed reads web/dist relative to the server crate
COPY --from=web /app/web/dist ./web/dist
RUN cargo build --release --locked -p email-server

FROM debian:bookworm-20251117-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=server /app/target/release/email /usr/local/bin/email
ENV EMAIL_BIND=0.0.0.0:8080 \
    EMAIL_DB_PATH=/data/mail.db
WORKDIR /data
VOLUME /data
EXPOSE 8080
CMD ["email"]
