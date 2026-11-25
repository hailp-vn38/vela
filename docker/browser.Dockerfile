# Browser engine for the `browser` module (Crawl / SiteAuth / Trusted roles).
# Pre-built release binary, pinned by version and SHA-256; V8 is never built in this repo.
# To upgrade: change OBSCURA_VERSION and both digests (GitHub release asset "digest" field),
# then rerun the browser verification script and the real-browser tests.
FROM debian:bookworm-slim AS fetch
ARG TARGETARCH
ARG OBSCURA_VERSION=v0.2.7
ARG OBSCURA_SHA256_AMD64=11b53d27cd743e00e196e216920e7f3f794cf378e3f1792b8d25d3beabaf9cad
ARG OBSCURA_SHA256_ARM64=4ee0aeeb38fa8bb2cb004ba104abe1c79f1bdfd02f51672c694e8234a5ae0e5c
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) arch=x86_64; sha="$OBSCURA_SHA256_AMD64" ;; \
      arm64) arch=aarch64; sha="$OBSCURA_SHA256_ARM64" ;; \
      *) echo "unsupported arch: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/obscura.tar.gz \
      "https://github.com/h4ckf0r0day/obscura/releases/download/${OBSCURA_VERSION}/obscura-${arch}-linux.tar.gz"; \
    echo "${sha}  /tmp/obscura.tar.gz" | sha256sum -c -; \
    mkdir /out && tar -xzf /tmp/obscura.tar.gz -C /out; \
    ls -l /out

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates fonts-noto-core socat \
    && rm -rf /var/lib/apt/lists/*
COPY --from=fetch /out/obscura /out/obscura-worker /usr/local/bin/
COPY docker/browser-entrypoint.sh /usr/local/bin/browser-entrypoint
USER 1000:1000
EXPOSE 9222
# The CDP port 9222 is a socat relay to obscura on loopback; never publish it (see browser-cdp network).
ENTRYPOINT ["/usr/local/bin/browser-entrypoint"]
