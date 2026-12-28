#!/bin/bash
# Xuất lại ảnh nền nhúng vào firmware (assets/nen) từ mau.html, thiet-lap-cho.html, nhac-loi.html, ba-man.html, hen-gio.html, kham-pha.html, ruong-bac-thang.html và man-theo-canh.html (cần Chrome và mạng để tải font icon).
# Ảnh màn hình trong anh/ thì chụp từ bản sim: chup-sim.sh. Dùng:
#   docs/giao-dien/chup.sh            tất cả
#   docs/giao-dien/chup.sh nen/rbt    chỉ các ảnh có tên bắt đầu như vậy
set -u
cd "$(dirname "$0")"
export CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" DIR="$PWD" TMP_SHOT="$(mktemp -d)"
trap 'rm -rf "$TMP_SHOT"' EXIT
mkdir -p ../../assets/nen
one() {
    # Chrome có thể ghi ảnh xong mà không thoát: có ảnh thì tự dừng nó
    local p="$TMP_SHOT/${1//\//_}" out pid page=mau.html size=720,720 to="$DIR/../../assets/$1.png"
    case "$2" in m=*) page=thiet-lap-cho.html ;; esac
    case "$1" in nen/nl-*) page=nhac-loi.html ;; esac
    case "$1" in nen/doi*) page=ba-man.html ;; esac
    case "$1" in nen/hg-*) page=hen-gio.html ;; esac
    case "$1" in nen/bia*) page=kham-pha.html ;; esac
    case "$1" in nen/rbt-*) page=ruong-bac-thang.html ;; esac
    case "$2" in hinh=*) page=man-theo-canh.html ;; esac
    case "$1" in nen/thuyen) size=90,90 ;; nen/hg-thuyen) size=132,132 ;; nen/nl-chuong) size=264,264 ;; nen/nl-dong-ho) size=250,250 ;; nen/nl-song1) size=720,30 ;; nen/nl-song2) size=720,26 ;; nen/doi1) size=720,206 ;; nen/doi2) size=220,76 ;; nen/bia-nho*) size=216,216 ;; nen/bia*) size=320,320 ;; nen/rbt-nha) size=124,104 ;; nen/rbt-co) size=120,124 ;; nen/tp-xe) size=146,64 ;; esac
    out="$p.png"
    "$CHROME" --headless=new --user-data-dir="$p" --hide-scrollbars --force-device-scale-factor=1 --window-size=$size --default-background-color=00000000 \
        --virtual-time-budget=2500 --screenshot="$out" "file://$DIR/$page?s=1&$2" >"$p.log" 2>&1 &
    pid=$!
    for _ in $(seq 100); do
        grep -q "written to file" "$p.log" && break
        kill -0 $pid 2>/dev/null || break
        sleep 0.2
    done
    kill $pid 2>/dev/null
    wait $pid 2>/dev/null
    if [ -s "$out" ]; then mv "$out" "$to"; else echo "lỗi: $1"; return 1; fi
}
export -f one
grep "^${1:-}" <<'LIST' | xargs -P 5 -L 1 bash -c 'one "$0" "$1"'
nen/chieu canh=dusk&nen
nen/ngay canh=day&nen
nen/dem canh=night&nen
nen/ngay-mua mai&nen
nen/rbt-ngay-ghim canh=ngay&man=ghim&nen
nen/rbt-ngay-chinh canh=ngay&man=chinh&nen
nen/rbt-ngay-ungdung canh=ngay&man=ungdung&nen
nen/rbt-mua-ghim canh=mua&man=ghim&nen
nen/rbt-mua-chinh canh=mua&man=chinh&nen
nen/rbt-mua-ungdung canh=mua&man=ungdung&nen
nen/rbt-chieu-ghim canh=chieu&man=ghim&nen
nen/rbt-chieu-chinh canh=chieu&man=chinh&nen
nen/rbt-chieu-ungdung canh=chieu&man=ungdung&nen
nen/rbt-dem-ghim canh=dem&man=ghim&nen
nen/rbt-dem-chinh canh=dem&man=chinh&nen
nen/rbt-dem-ungdung canh=dem&man=ungdung&nen
nen/tl-chao m=chao&nen
nen/tl-wifi m=wifi&nen
nen/tl-mat-khau m=pw&nen
nen/tl-noi m=noi&nen
nen/tl-server m=server&nen
nen/tl-noi-server m=noiserver&nen
nen/tl-ma m=ma&nen
nen/rbt-nha hinh=nha
nen/rbt-co hinh=co
nen/tp-xe hinh=xe
nen/thuyen m=thuyen
nen/hg-thuyen thuyen
nen/nl-chuong m=chuong
nen/nl-dong-ho m=dongho
nen/nl-song1 m=song1
nen/nl-song2 m=song2
nen/doi1 doi1
nen/doi2 doi2
nen/bia-1 bia=1&co=320
nen/bia-nho-1 bia=1&co=216
nen/bia-2 bia=2&co=320
nen/bia-nho-2 bia=2&co=216
nen/bia-3 bia=3&co=320
nen/bia-nho-3 bia=3&co=216
nen/bia-4 bia=4&co=320
nen/bia-nho-4 bia=4&co=216
nen/bia-5 bia=5&co=320
nen/bia-nho-5 bia=5&co=216
nen/bia-6 bia=6&co=320
nen/bia-nho-6 bia=6&co=216
nen/bia-7 bia=7&co=320
nen/bia-nho-7 bia=7&co=216
LIST
