#!/bin/sh
# Biên dịch chéo cho bo trong Docker, liên kết tĩnh. Kết quả: build-board/vela-panel
set -e
cd "$(dirname "$0")/.."
scripts/fetch-deps.sh
IMG=vela-panel-armhf:2                       # tăng số khi sửa docker/Dockerfile
docker image inspect $IMG >/dev/null 2>&1 || docker build -t $IMG docker
docker run --rm -v "$PWD":/src -w /src $IMG sh -c '
  cmake -S . -B build-board -DPLATFORM=board -DCMAKE_TOOLCHAIN_FILE=docker/toolchain-armhf.cmake &&
  cmake --build build-board -j"$(nproc)" &&
  arm-linux-gnueabihf-strip build-board/vela-panel &&
  file build-board/vela-panel && ls -l build-board/vela-panel'
