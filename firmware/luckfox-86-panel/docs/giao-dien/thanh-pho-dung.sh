#!/bin/bash
# Dựng lại ảnh theme Thành phố bằng thanh-pho-dung.html (cần Chrome, GPU và ffmpeg; mỗi cảnh chừng 45 giây). Dùng:
#   docs/giao-dien/thanh-pho-dung.sh [ngay mua chieu dem]
# Ra: thanh-pho/<cảnh>.jpg cho mẫu, assets/nen/tp-<cảnh>-<màn>.jpg nhúng vào firmware (JPEG thường, 4:2:0: tjpgd không đọc được kiểu 4:4:4 của ffmpeg)
set -eu
cd "$(dirname "$0")"
CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
[ $# -gt 0 ] || set -- ngay mua chieu dem
for c in "$@"; do
    "$CHROME" --headless=new --enable-logging=stderr --disable-gpu-watchdog --user-data-dir="$T/chrome" --hide-scrollbars --force-device-scale-factor=1 \
        --window-size=2160,720 --timeout=300000 --screenshot="$T/$c.png" "file://$PWD/thanh-pho-dung.html?canh=$c&mau=${MAU:-480}" >"$T/log" 2>&1 &
    pid=$!
    for _ in $(seq 600); do grep -q "written to file" "$T/log" && break; kill -0 $pid 2>/dev/null || break; sleep 0.5; done
    kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true         # Chrome có thể ghi ảnh xong mà không thoát
    [ -s "$T/$c.png" ] || { echo "lỗi: $c"; exit 1; }
    ffmpeg -loglevel error -y -i "$T/$c.png" -q:v 2 -pix_fmt yuvj444p "thanh-pho/$c.jpg"
    for m in 0:ghim 720:chinh 1440:ungdung; do
        ffmpeg -loglevel error -y -i "$T/$c.png" -vf "crop=720:720:${m%%:*}:0" -q:v 2 -pix_fmt yuvj420p "../../assets/nen/tp-$c-${m##*:}.jpg"
    done
done
