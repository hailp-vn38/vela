# Biên dịch chéo music-player (Rust) cho Luckfox Pico 86 Panel. Cùng GCC và glibc với docker/Dockerfile.
FROM rust:1.98.1-slim-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends \
        gcc-arm-linux-gnueabihf g++-arm-linux-gnueabihf libc6-dev-armhf-cross cmake make file \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add armv7-unknown-linux-gnueabihf
