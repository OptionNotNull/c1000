# syntax=docker/dockerfile:1
FROM node:24-slim AS web
WORKDIR /src/web
RUN npm install -g pnpm@11.20.0
COPY web/package.json web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1.99-slim-bookworm AS server
WORKDIR /src
COPY server/Cargo.toml server/Cargo.lock ./
COPY server/build.rs ./
COPY server/proto proto
COPY server/src src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/server /c1000

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source=https://github.com/OptionNotNull/c1000
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -r -u 10001 c1000
COPY --from=server /c1000 /usr/local/bin/c1000
COPY --from=web /src/web/dist /srv/web
USER c1000
ENV PORT=8080 C1000_STATIC=/srv/web RUST_LOG=info
EXPOSE 8080
HEALTHCHECK --interval=5s --timeout=3s --start-period=5s --retries=6 \
    CMD bash -c 'exec 3<>/dev/tcp/127.0.0.1/8080 && printf "GET /health HTTP/1.0\r\n\r\n" >&3 && grep -q "^ok" <&3'
ENTRYPOINT ["c1000"]
