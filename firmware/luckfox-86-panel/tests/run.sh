#!/bin/sh
# Build và chạy test lõi thoại trên máy tính (không cần màn hình, micro hay vela-server).
set -e
cd "$(dirname "$0")/.."
scripts/fetch-deps.sh
cmake -S . -B build-test -DPLATFORM=test >/dev/null
cmake --build build-test -j"$(getconf _NPROCESSORS_ONLN)" >build-test/build.log 2>&1 || { grep -E 'error|warning' build-test/build.log; exit 1; }
export VELA_MUSIC_PLAYER="$PWD/tests/fake_music_player.py"      # không gọi YouTube khi test
python3 tests/check_lang.py
sh tests/test_slots.sh
./build-test/test_protocol
./build-test/test_mcp
./build-test/test_weather
./build-test/test_countdown
./build-test/test_lunar
./build-test/test_fingers
./build-test/test_wake_word
if [ "$(uname)" = Linux ]; then ./build-test/test_pcm_board; ./build-test/test_wifi; fi      # aplay, arecord, wpa_cli giả
PORT=${PORT:-18473}
python3 tests/mock_server.py "$PORT" >build-test/mock.log 2>&1 &
MOCK=$!
HOME=$(mktemp -d); export HOME
trap 'kill $MOCK 2>/dev/null; wait $MOCK 2>/dev/null || true; rm -rf "$HOME"' EXIT
mkdir "$HOME/update" "$HOME/tools" "$HOME/store" "$HOME/reminder" "$HOME/todo" "$HOME/briefing" "$HOME/quiet" "$HOME/pins" "$HOME/web" "$HOME/web_action" "$HOME/album" "$HOME/scenery" "$HOME/lang"           # các test có lưu file, để riêng
HOME=$HOME/tools ./build-test/test_device_tools
HOME=$HOME/tools ./build-test/test_player
HOME=$HOME/store ./build-test/test_storage
HOME=$HOME/quiet ./build-test/test_quiet
HOME=$HOME/lang ./build-test/test_lang
HOME=$HOME/pins ./build-test/test_pin_grid
PANEL_WEB_PORT=$((PORT + 1)) HOME=$HOME/web ./build-test/test_web
HOME=$HOME/web_action ./build-test/test_web_action
HOME=$HOME/album ./build-test/test_album
HOME=$HOME/scenery ./build-test/test_scenery
HOME=$HOME/reminder ./build-test/test_reminder
HOME=$HOME/todo ./build-test/test_todo
HOME=$HOME/briefing ./build-test/test_briefing
sleep 0.5
VELA_SERVER=127.0.0.1:$PORT ./build-test/test_news || { cat build-test/mock.log; exit 1; }
VELA_SERVER=127.0.0.1:$PORT HOME=$HOME/update ./build-test/test_update || { cat build-test/mock.log; exit 1; }
VELA_SERVER=127.0.0.1:$PORT ./build-test/test_session || { cat build-test/mock.log; exit 1; }
! grep VIOLATION build-test/mock.log
