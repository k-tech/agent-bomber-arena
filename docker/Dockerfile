# Agent Bomber Arena: web build + Rust server in one image.
# Build from the repository root:  docker build -f docker/Dockerfile -t agent-arena .

FROM node:24-bookworm-slim AS web
WORKDIR /src/apps/web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci
COPY apps/web/ ./
RUN npm run build

FROM rust:1-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps/server ./apps/server
COPY apps/sim ./apps/sim
RUN cargo build --release -p arena-server -p arena-sim

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home /app --uid 10001 arena
WORKDIR /app
COPY --from=server /src/target/release/arena-server /src/target/release/arena-sim /usr/local/bin/
COPY --from=web /src/apps/web/dist ./web
RUN mkdir -p /app/data && chown arena /app/data
USER arena
ENV ARENA_ADDR=0.0.0.0:8780 \
    ARENA_DB=/app/data/arena.db \
    ARENA_STATIC_DIR=/app/web \
    RUST_LOG=info
EXPOSE 8780
VOLUME ["/app/data"]
HEALTHCHECK --interval=30s --timeout=3s CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8780"]
CMD ["arena-server"]
