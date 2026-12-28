# api and worker: one image, two commands. Build context: the repository root.
FROM rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS build
WORKDIR /src
# rust-toolchain.toml also lists clippy and rustfmt. The build doesn't need them.
ENV RUSTUP_TOOLCHAIN=1.100.0 SQLX_OFFLINE=true
COPY . .
RUN cargo build --release --locked --bin api --bin worker

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/api /src/target/release/worker /usr/local/bin/
COPY LICENSE /usr/share/doc/rainbowshoes/
USER 10001:10001
EXPOSE 8080
CMD ["api"]
