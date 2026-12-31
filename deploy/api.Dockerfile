# api and worker: one image, two commands. Build context: the repository root.
FROM rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS build
WORKDIR /src
# rust-toolchain.toml also lists clippy and rustfmt. The build doesn't need them.
ENV RUSTUP_TOOLCHAIN=1.100.0 SQLX_OFFLINE=true
COPY . .
RUN cargo build --release --locked --bin api --bin worker

# The dictionary the worker splits product texts with: the file OpenSearch has too
# (deploy/opensearch/Dockerfile). The host serves no HTTPS; the checksum guards the download.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS dictionary
RUN apt-get update && apt-get install -y --no-install-recommends unzip
ADD --checksum=sha256:7001000b26608be75e6d58501b0afacf2020de5176e567e9b16a75d7aab21199 \
    http://sudachi.s3-website-ap-northeast-1.amazonaws.com/sudachidict/sudachi-dictionary-20261015-core.zip \
    /tmp/dictionary.zip
RUN unzip -q /tmp/dictionary.zip -d /tmp/unpacked && mv /tmp/unpacked/sudachi-dictionary-20261015 /dictionary

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/api /src/target/release/worker /usr/local/bin/
# system_core.dic, LEGAL and the license travel together.
COPY --from=dictionary /dictionary/ /usr/share/sudachi/
ENV SUDACHI_DICTIONARY=/usr/share/sudachi/system_core.dic
COPY LICENSE /usr/share/doc/rainbowshoes/
USER 10001:10001
EXPOSE 8080
CMD ["api"]
