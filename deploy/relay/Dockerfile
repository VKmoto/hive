FROM rust:1-bookworm AS builder

WORKDIR /src
ENV CARGO_BUILD_JOBS=2
COPY core ./core
COPY relay ./relay
RUN cargo build --manifest-path relay/Cargo.toml --release

FROM debian:bookworm-slim

RUN useradd --system --uid 10001 --create-home --shell /usr/sbin/nologin roy
COPY --from=builder /src/relay/target/release/roy-relay /usr/local/bin/roy-relay
USER roy
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/roy-relay"]
