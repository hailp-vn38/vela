#!/bin/sh
# S99lvgl chọn bản nào để chạy và khi nào quay về bản cũ (không cần bo)
set -e
cd "$(dirname "$0")/.."
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
export VELA_UPDATE_DIR=$D
pick() { sh scripts/S99lvgl pick; }
expect() { [ "$1" = "$2" ] || { echo "FAIL $3: được $1, cần $2"; exit 1; }; }
for v in cu moi; do mkdir "$D/$v"; printf '#!/bin/sh\n' > "$D/$v/vela-panel"; chmod 755 "$D/$v/vela-panel"; done

expect "$(pick)" /usr/bin/86UI_demo "chưa cài bản nào"
echo cu > "$D/current"
expect "$(pick)" "$D/cu/vela-panel" "bản đã cài"
echo cu > "$D/previous"; echo 0 > "$D/trial"
expect "$(pick)" "$D/cu/vela-panel" "mất điện trước khi đổi bản"
[ ! -f "$D/trial" ] || { echo "FAIL còn trial"; exit 1; }
echo 0 > "$D/trial"; echo moi > "$D/current"
for i in 1 2 3; do expect "$(pick)" "$D/moi/vela-panel" "chạy thử lần $i"; done
expect "$(pick)" "$D/cu/vela-panel" "chạy thử hỏng ba lần"
if [ -d "$D/moi" ] || [ -f "$D/trial" ]; then echo "FAIL chưa dọn bản hỏng"; exit 1; fi
expect "$(pick)" "$D/cu/vela-panel" "sau khi quay về"
mkdir "$D/moi"; cp "$D/cu/vela-panel" "$D/moi/"
echo rác > "$D/trial"; echo moi > "$D/current"
expect "$(pick)" "$D/moi/vela-panel" "file trial hỏng"
expect "$(cat "$D/trial")" 1 "file trial hỏng thì đếm lại"
echo 3 > "$D/trial"; mkdir "$D/current.tmp"                                # không ghi được current
expect "$(pick 2>/dev/null)" "$D/moi/vela-panel" "không quay về được"
if [ ! -d "$D/moi" ] || [ ! -f "$D/trial" ]; then echo "FAIL xóa bản duy nhất chạy được"; exit 1; fi
echo "slots: ok"
