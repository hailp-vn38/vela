#!/bin/sh
# Bản chạy thử trên máy tính. Cần cmake + SDL2 (macOS: brew install cmake sdl2). Chạy: ./build-sim/vela-panel
set -e
cd "$(dirname "$0")/.."
scripts/fetch-deps.sh
PREFIX=; command -v brew >/dev/null 2>&1 && PREFIX="-DCMAKE_PREFIX_PATH=$(brew --prefix sdl2)"
cmake -S . -B build-sim -DPLATFORM=sim $PREFIX
cmake --build build-sim -j"$(getconf _NPROCESSORS_ONLN)"
# Trình phát nhạc (crates/music). Thiếu Rust thì sim vẫn chạy, chỉ không phát được nhạc
if command -v cargo >/dev/null 2>&1; then
  (cd ../.. && CARGO_TARGET_DIR="$PWD/firmware/luckfox-86-panel/build-sim/cargo" cargo build --quiet --release -p music --bin music-player)
  cp build-sim/cargo/release/music-player build-sim/music-player.new
  mv build-sim/music-player.new build-sim/music-player      # chép đè lên file cũ thì macOS không cho chạy
else
  echo "Chưa có cargo: sim sẽ không phát được nhạc"
fi
