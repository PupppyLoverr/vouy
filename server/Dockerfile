# Vouy on your own server. Build it from the top folder of the project:
#   docker build -f server/Dockerfile -t vouy-server .

FROM debian:trixie-slim AS engine
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl xz-utils
RUN set -e; \
    case "$(uname -m)" in \
      x86_64) sum=3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a ;; \
      aarch64) sum=a1546d5646eb184437918d6635ca6b762a0e889eac09cef720ee7a1ed3fe7795 ;; \
      *) echo "Only x86_64 and aarch64 work" >&2; exit 1 ;; \
    esac; \
    curl -fsSL --retry 3 -o /zig.tar.xz "https://ziglang.org/download/0.17.1/zig-$(uname -m)-linux-0.17.1.tar.xz"; \
    echo "$sum  /zig.tar.xz" | sha256sum -c -; \
    mkdir /zig && tar -xJf /zig.tar.xz -C /zig --strip-components=1
WORKDIR /vouy
COPY build.zig build.zig.zon build_cold_blobs.zig build_test_env.zig ./
COPY src src
RUN /zig/zig build -Dtarget="$(uname -m)-linux-musl" -Doptimize=ReleaseFast --prefix /out

FROM rust:1-trixie AS server
WORKDIR /server
COPY server/Cargo.toml server/Cargo.lock ./
COPY server/src src
RUN cargo test --locked && cargo build --release --locked

FROM debian:trixie-slim
# What an agent reaches for. The system is read-only later, so it is all here.
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl git jq nodejs npm openssh-client python3 python3-venv ripgrep tini unzip \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --home-dir /data/home --shell /bin/bash vouy \
    && install -d -m 0755 /data && install -d -o vouy -g vouy -m 0755 /work && install -d -o vouy -g vouy -m 0700 /data/home
COPY --from=engine /out/bin/vouy /usr/local/bin/vouy
COPY --from=server /server/target/release/vouy-server /usr/local/bin/vouy-server
COPY LICENSE /usr/share/doc/vouy/LICENSE
COPY LICENSES /usr/share/doc/vouy/LICENSES
ENV VOUY_DATA=/data VOUY_WORK=/work
VOLUME ["/data", "/work"]
EXPOSE 7332
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["vouy-server", "health"]
# It starts as root only to hand each engine to the user "vouy", who can't read
# the server's keys. compose.yaml takes away the rest of root's rights.
ENTRYPOINT ["tini", "--", "vouy-server"]
LABEL org.opencontainers.image.source="https://github.com/mohameodo/vouy" \
      org.opencontainers.image.description="Vouy on your own server" \
      org.opencontainers.image.licenses="AGPL-3.0-only"
