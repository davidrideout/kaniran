# kaniran-server image, dictionary archive included.
#
# Build and push with the Makefile (stamps the commit + build time that
# GET /health reports):
#   KANIRAN_FST_RKYV=/abs/path/to/kaniran_jmdict_2026_12_09_fst.rkyv \
#     make kaniran-server-build-and-push
#
# Run:
#   docker run --rm -p 3000:3000 ghcr.io/davidrideout/kaniran-server:latest
#
# Everything added to the image is under /code. The archive sits at
# /code/kaniran.rkyv (DATABASE_URL points there). To use
# another archive, mount it and override DATABASE_URL.
#
# The archive is memory-mapped read-only; under a container memory limit
# its pages are reclaimable page cache, so only the heap has to fit.

# Dictionary archive: a directory holding `kaniran.rkyv`, passed as
# `--build-context archive=<dir>`. Without it the COPY --from=archive below
# fails with `lstat /kaniran.rkyv: no such file or directory`.
FROM scratch AS archive

FROM rust:1.96-bookworm AS builder
WORKDIR /code
COPY Cargo.toml Cargo.lock ./
COPY kaniran-core ./kaniran-core
COPY kaniran-cli ./kaniran-cli
COPY kaniran-audit ./kaniran-audit
COPY kaniran-loader ./kaniran-loader
COPY kaniran-server ./kaniran-server
# Compile-time stamps read by kaniran-server's build_info; unset → "unknown".
ARG KANIRAN_GIT_COMMIT
ARG KANIRAN_BUILD_TIMESTAMP
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/code/target \
    cargo build --release -p kaniran-server \
    && mkdir -p bin && cp target/release/kaniran-server bin/kaniran-server

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source=https://github.com/davidrideout/kaniran
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /code
# Archive layer before the binary layer: code-only rebuilds reuse it from cache.
COPY --from=archive kaniran.rkyv /code/kaniran.rkyv
COPY --from=builder /code/bin/kaniran-server /code/kaniran-server
ENV KANIRAN_HTTP_HOST=0.0.0.0 KANIRAN_HTTP_PORT=3000 \
    DATABASE_URL=memory:///code/kaniran.rkyv
EXPOSE 3000
ENTRYPOINT ["/code/kaniran-server"]
