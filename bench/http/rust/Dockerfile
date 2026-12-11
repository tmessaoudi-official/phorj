# The Rust bench server (src/main.rs): hyper 1 + tokio + rusqlite (bundled SQLite), built from the committed
# Cargo.lock, run on the same Debian as the others.
FROM rust:1-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
# A proxy that re-terminates TLS (a claude.ai cloud session) hands its CA bundle in as an optional secret;
# on the PC the secret is empty and the image's own roots are used.
RUN --mount=type=secret,id=ccs_ca,required=false \
    if [ -s /run/secrets/ccs_ca ]; then export CARGO_HTTP_CAINFO=/run/secrets/ccs_ca SSL_CERT_FILE=/run/secrets/ccs_ca; fi; \
    cargo build --release --locked && cp target/release/http-bench-rust /http-bench-rust

FROM debian:trixie-slim
COPY --from=build /http-bench-rust /http-bench-rust
