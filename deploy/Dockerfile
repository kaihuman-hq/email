# Build from repo root: docker build -f deploy/Dockerfile .
# Base images are pinned by digest (Renovate updates tag + digest together).
FROM node:24.12.0-bookworm-slim@sha256:7326fb2dbdce998edd72140946851be64ef4a643e8715e138ca467e8e9d92c99 AS web
RUN corepack enable
WORKDIR /app/web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
# --ignore-scripts: wrangler pulls esbuild, sharp and workerd, whose install scripts pnpm refuses
# unless approved; the vite build needs none of them (same flag as the deploy workflows).
RUN pnpm install --frozen-lockfile --ignore-scripts
COPY web/ ./
RUN pnpm build

FROM rust:1.99.1-slim-bookworm@sha256:f2c004e3d2d8b547e8cf7ffbc29205385f4e71d23e53e4e383065db5e9f822cd AS server
RUN apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates/ ./crates/
COPY server/ ./server/
# help.rs include_str!s the shared key table
COPY web/src/keymap.json ./web/src/keymap.json
# rust-embed reads web/dist relative to the server crate
COPY --from=web /app/web/dist ./web/dist
RUN cargo build --release --locked -p email-server

FROM debian:bookworm-20251117-slim@sha256:b4aa902587c2e61ce789849cb54c332b0400fe27b1ee33af4669e1f7e7c3e22f
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
RUN groupadd --system --gid 10001 app \
    && useradd --system --uid 10001 --gid app --home-dir /data --no-create-home app \
    && mkdir -p /data && chown app:app /data
COPY --from=server /app/target/release/email /usr/local/bin/email
COPY deploy/entrypoint.sh /usr/local/bin/entrypoint.sh
# Explicit: a non-executable entrypoint fails to start ("permission denied") whatever the git mode.
RUN chmod 0755 /usr/local/bin/entrypoint.sh
ENV EMAIL_BIND=0.0.0.0:8080 \
    EMAIL_DB_PATH=/data/mail.db
WORKDIR /data
VOLUME /data
EXPOSE 8080
# Starts as root only for the one-time /data chown of a root-created volume, then drops to
# uid 10001 (see entrypoint.sh).
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["email"]
