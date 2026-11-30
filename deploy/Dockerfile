# Build from repo root: docker build -f deploy/Dockerfile .
FROM node:22-slim AS web
RUN corepack enable
WORKDIR /app/web
COPY web/package.json web/pnpm-lock.yaml* ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1-slim-bookworm AS server
RUN apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY server/ ./server/
# rust-embed reads web/dist relative to the server crate
COPY --from=web /app/web/dist ./web/dist
WORKDIR /app/server
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=server /app/server/target/release/email /usr/local/bin/email
ENV EMAIL_DB_PATH=/data/mail.db
VOLUME /data
EXPOSE 8080
CMD ["email"]
