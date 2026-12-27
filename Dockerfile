FROM docker.io/library/rust:1.100.1-bookworm AS build
WORKDIR /src

# Reuse the toolchain layer until the locked wasm-bindgen version changes.
COPY Makefile Cargo.lock ./
RUN make setup
COPY Cargo.toml build.sh ./
COPY crates/ crates/
COPY tools/ tools/
COPY games/openarena/ games/openarena/
RUN make build && gzip -9k web/pkg/sector42_client_bg.wasm
COPY web/ web/
RUN chmod -R a+rX web

FROM docker.io/nginxinc/nginx-unprivileged:stable-alpine
COPY --chown=101:101 nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /src/web/ /web/
USER 101:101
EXPOSE 8080
