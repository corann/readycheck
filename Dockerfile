# syntax=docker/dockerfile:1
# Static musl binary on distroless/static: no libc or OpenSSL in the image, only the binary,
# CA certificates, timezone data and a nonroot user. TLS uses rustls with compiled-in roots.
FROM rust:1-alpine AS builder
# ring (rustls' crypto) has a little C code; musl-dev provides the headers and static libc.
RUN apk add --no-cache musl-dev
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p readycheck-bot \
    && cp target/release/readycheck /usr/local/bin/readycheck

FROM gcr.io/distroless/static-debian12:nonroot
COPY --from=builder /usr/local/bin/readycheck /usr/local/bin/readycheck
# Numeric UID/GID of distroless' "nonroot": Kubernetes can only verify runAsNonRoot for a
# numeric user, and refuses to start an image whose USER is a name.
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/readycheck"]
