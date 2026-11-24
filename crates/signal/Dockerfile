# Compila puente-signal estático (musl) y lo mete en una imagen mínima.
# Contexto de build: la raíz del repo.  docker build -f crates/signal/Dockerfile -t puente-signal .
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY app app
RUN cargo build --release -p puente-signal && cp target/release/puente-signal /puente-signal

FROM alpine:3
RUN adduser -D -H -u 10001 puente
COPY --from=build /puente-signal /usr/local/bin/puente-signal
USER puente
ENTRYPOINT ["/usr/local/bin/puente-signal"]
