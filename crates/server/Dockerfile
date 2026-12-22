# The Waymark sync server. Build from the repository root:
#   docker build -f crates/server/Dockerfile -t waymark-server .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
# The workspace aborts on panic (right for the apps); a server should fail one request instead.
ENV CARGO_PROFILE_RELEASE_PANIC=unwind
RUN cargo build --release --locked -p waymark-server

FROM debian:bookworm-slim
# No ca-certificates needed: the Let's Encrypt client carries its own root list.
RUN useradd --system --uid 10001 --no-create-home --home-dir /data waymark \
    && mkdir /data && chown waymark /data
COPY --from=build /src/target/release/waymark-server /usr/local/bin/waymark-server
USER waymark
ENV WAYMARK_DATA_DIR=/data
VOLUME /data
# 443 and 80 with WAYMARK_DOMAIN; 8080 behind a proxy.
EXPOSE 443 80 8080
ENTRYPOINT ["waymark-server"]
