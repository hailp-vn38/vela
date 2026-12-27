#!/bin/sh
# Đóng gói bản đã build để tải lên trang Firmware của web quản trị. Chạy sau build-board.sh và build-music.sh.
# Kết quả: build-board/package/ gồm vela-panel, music-player và manifest.json; chọn cả ba file khi tải lên.
set -e
cd "$(dirname "$0")/.."
OUT=build-board/package
[ -f build-board/vela-panel ] || { echo "Chưa có build-board/vela-panel: chạy scripts/build-board.sh trước"; exit 1; }
[ -f build-board/music-player ] || { echo "Chưa có build-board/music-player: chạy scripts/build-music.sh trước"; exit 1; }
rm -rf $OUT
mkdir $OUT
cp build-board/vela-panel build-board/music-player $OUT/
VERSION=$(sed -n 's/^#define FIRMWARE_VERSION "\(.*\)"/\1/p' src/voice/device.h)
if command -v sha256sum >/dev/null; then sum() { sha256sum "$1" | cut -d' ' -f1; }; else sum() { shasum -a 256 "$1" | cut -d' ' -f1; }; fi
artifact() { printf '{"kind": "%s", "file": "%s", "size": %d, "sha256": "%s"}' "$1" "$2" "$(wc -c < $OUT/$2)" "$(sum $OUT/$2)"; }
cat > $OUT/manifest.json <<EOF
{
  "schema_version": 1,
  "status": "succeeded",
  "board_type": "luckfox-86-panel",
  "board_name": "luckfox-86-panel-1408",
  "firmware_version": "$VERSION",
  "firmware_source_revision": "$(git rev-parse HEAD 2>/dev/null)",
  "artifacts": [
    $(artifact app vela-panel),
    $(artifact music music-player)
  ]
}
EOF
echo "Đã đóng gói bản $VERSION, mã $(scripts/build-id.sh $OUT | cut -c1-12), vào $OUT/"
