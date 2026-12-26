# no crates to download, so the build needs only the compiler and system libraries
FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends libsqlcipher-dev libssl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY web web
RUN cargo build --release --locked

FROM debian:trixie-slim
# tzdata makes 2am mean your 2am, curl carries the tls to plaid, and qrencode draws the
# code that sets up an authenticator app
RUN apt-get update \
    && apt-get install -y --no-install-recommends libsqlcipher1 libssl3t64 qrencode curl ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 -m 700 /data
COPY --from=build /src/target/release/sprout /usr/local/bin/sprout
USER 10001:10001
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=60s --timeout=5s --start-period=10s \
    CMD ["curl", "-qfsS", "-o", "/dev/null", "http://127.0.0.1:8080/healthz"]
CMD ["sprout"]
