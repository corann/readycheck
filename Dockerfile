# syntax=docker/dockerfile:1
FROM rust:1-slim-bookworm AS builder
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p readycheck-bot \
    && cp target/release/readycheck /usr/local/bin/readycheck

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /usr/local/bin/readycheck /usr/local/bin/readycheck
USER nonroot
ENTRYPOINT ["/usr/local/bin/readycheck"]
