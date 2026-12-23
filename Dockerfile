# syntax=docker/dockerfile:1

# Multi-arch image:
#   docker buildx build --platform linux/amd64,linux/arm64 -t spoolodex .
#
# Pi 3, 4, 5 and Zero 2 W are linux/arm64. Pi 2 is linux/arm/v7 (see the note
# at the bottom). Everything is static musl, so the runtime image needs no libc
# compatibility layer.

FROM rust:1-alpine AS builder

# build-base and perl are needed to compile ring, which rustls depends on.
RUN apk add --no-cache build-base perl

WORKDIR /src

# Build the dependency graph first. The placeholder sources mean editing actual
# code does not invalidate the cached dependency layer.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && printf '' > src/lib.rs \
    && cargo build --release --locked

COPY . .

# `cargo clean -p` is not optional: BuildKit may reuse the layer above, and a
# plain `cargo build` has been observed to consider the placeholder's
# fingerprint still fresh, silently shipping the 373 KB placeholder binary.
# The size assertion makes that failure loud instead of mysterious.
RUN cargo clean -p spoolodex --release \
    && cargo build --release --locked \
    && test "$(stat -c %s target/release/spoolodex)" -gt 1000000

FROM alpine:3.25 AS runtime

RUN apk add --no-cache ca-certificates tzdata \
    && adduser -D -u 10001 -h /data spoolodex \
    && mkdir -p /data \
    && chown -R spoolodex:spoolodex /data

COPY --from=builder /src/target/release/spoolodex /usr/local/bin/spoolodex

ENV DATA_DIR=/data \
    RUST_LOG=info

USER spoolodex
WORKDIR /data
EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD wget -qO- http://127.0.0.1:8080/healthz >/dev/null || exit 1

ENTRYPOINT ["spoolodex"]

# Pi 2 (armv7) is not covered by the manifests above. Build it explicitly:
#   docker buildx build --platform linux/arm/v7 -t spoolodex:armv7 .
# It compiles under emulation, so it is slow, but it produces a working binary.
