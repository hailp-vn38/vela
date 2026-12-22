#!/bin/sh
# Bản chạy thử trên máy tính. Cần cmake + SDL2 (macOS: brew install cmake sdl2). Chạy: ./build-sim/vela-panel
set -e
cd "$(dirname "$0")/.."
scripts/fetch-deps.sh
PREFIX=; command -v brew >/dev/null 2>&1 && PREFIX="-DCMAKE_PREFIX_PATH=$(brew --prefix sdl2)"
cmake -S . -B build-sim -DPLATFORM=sim $PREFIX
cmake --build build-sim -j"$(getconf _NPROCESSORS_ONLN)"
