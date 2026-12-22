#!/bin/sh
# Build và chạy test lõi thoại trên máy tính (không cần màn hình, micro hay vela-server).
set -e
cd "$(dirname "$0")/.."
scripts/fetch-deps.sh
cmake -S . -B build-test -DPLATFORM=test >/dev/null
cmake --build build-test -j"$(getconf _NPROCESSORS_ONLN)" >build-test/build.log 2>&1 || { grep -E 'error|warning' build-test/build.log; exit 1; }
./build-test/test_protocol
./build-test/test_mcp
./build-test/test_weather
./build-test/test_countdown
./build-test/test_reminder
./build-test/test_lunar
./build-test/test_wake_word
PORT=${PORT:-18473}
python3 tests/mock_server.py "$PORT" >build-test/mock.log 2>&1 &
MOCK=$!
HOME=$(mktemp -d); export HOME
mkdir "$HOME/tools"; HOME=$HOME/tools ./build-test/test_device_tools      # tool lưu cài đặt, để riêng
trap 'kill $MOCK 2>/dev/null; wait $MOCK 2>/dev/null || true; rm -rf "$HOME"' EXIT
sleep 0.5
VELA_SERVER=127.0.0.1:$PORT ./build-test/test_session || { cat build-test/mock.log; exit 1; }
! grep VIOLATION build-test/mock.log
