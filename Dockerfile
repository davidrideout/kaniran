# kaniran-server image.
#
# Build (from the repo root):
#   docker build -t kaniran-server .
#
# Run with the FST archive supplied from a volume or bind mount:
#   docker run --rm -p 3000:3000 \
#     -v /abs/path/to/corpus:/corpus:ro \
#     -e DATABASE_URL=memory:///corpus/kaniran_ichiran_latest_fst.rkyv \
#     kaniran-server
#
# The archive is memory-mapped read-only; under a container memory limit
# its pages are reclaimable page cache, so only the heap has to fit.

FROM rust:1.96-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY kaniran-core ./kaniran-core
COPY kaniran-cli ./kaniran-cli
COPY kaniran-audit ./kaniran-audit
COPY kaniran-loader ./kaniran-loader
COPY kaniran-server ./kaniran-server
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release -p kaniran-server \
    && cp target/release/kaniran-server /kaniran-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /kaniran-server /usr/local/bin/kaniran-server
ENV KANIRAN_HTTP_HOST=0.0.0.0 KANIRAN_HTTP_PORT=3000
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/kaniran-server"]
