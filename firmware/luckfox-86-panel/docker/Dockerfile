# Môi trường biên dịch chéo cho Luckfox Pico 86 Panel (ARMv7 hard-float).
# Chạy native theo máy: arm64 trên Mac Apple Silicon (không qua Rosetta), amd64 trên PC. Debian có gcc-arm-linux-gnueabihf cho cả hai.
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
        gcc-arm-linux-gnueabihf g++-arm-linux-gnueabihf libc6-dev-armhf-cross cmake make file ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
