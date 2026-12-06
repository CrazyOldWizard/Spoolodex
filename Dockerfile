# syntax=docker/dockerfile:1

# Multi-arch: build with
#   docker buildx build --platform linux/arm64,linux/amd64 -t spoolodex .
# Pi 3/4/5 and Zero 2 W are arm64 (linux/arm64); Pi 2 is armv7 (linux/arm/v7).

FROM rust:1-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /src

# Build dependencies first so editing source does not re-download the world.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY . .
RUN cargo build --release --locked

FROM alpine:3.20
RUN apk add --no-cache ca-certificates \
    && adduser -D -u 10001 spoolodex \
    && mkdir -p /data \
    && chown spoolodex:spoolodex /data

COPY --from=builder /src/target/release/spoolodex /usr/local/bin/spoolodex

ENV DATA_DIR=/data \
    RUST_LOG=info
USER spoolodex
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["spoolodex"]
