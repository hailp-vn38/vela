#!/bin/sh
# Biên dịch chéo music-player (crates/music) cho bo trong Docker, liên kết tĩnh. Kết quả: build-board/music-player
set -e
cd "$(dirname "$0")/.."
IMG=vela-music-armhf:1                       # tăng số khi sửa docker/music.Dockerfile
docker image inspect $IMG >/dev/null 2>&1 || docker build -t $IMG -f docker/music.Dockerfile docker
mkdir -p build-board
docker run --rm -v "$PWD/../..":/src:ro -v "$PWD/build-board":/out -v vela-music-build:/build -w /src \
  -e CARGO_HOME=/build/cargo -e CARGO_TARGET_DIR=/build/target -e CARGO_PROFILE_RELEASE_STRIP=true \
  -e CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc \
  -e CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_RUSTFLAGS='-C target-feature=+crt-static -C target-cpu=cortex-a7' \
  -e CFLAGS_armv7_unknown_linux_gnueabihf='-mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard' \
  $IMG sh -c '
  cargo build --locked --release --target armv7-unknown-linux-gnueabihf -p music --bin music-player &&
  cp /build/target/armv7-unknown-linux-gnueabihf/release/music-player /out/ &&
  file /out/music-player && ls -l /out/music-player'
