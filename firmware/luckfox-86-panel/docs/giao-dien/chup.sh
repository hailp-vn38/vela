#!/bin/bash
# Xuất lại toàn bộ ảnh từ mau.html, thiet-lap-cho.html, nhac-loi.html, ba-man.html, ghim.html, thoi-tiet.html, hen-gio.html, loi-nhac.html, lich.html, he-thong.html, kham-pha.html, loi-bai-hat.html, loa.html, tin-tuc.html và viec-can-lam.html (cần Chrome và mạng để tải font icon). Dùng:
#   docs/giao-dien/chup.sh            tất cả
#   docs/giao-dien/chup.sh anh/do     chỉ các ảnh có tên bắt đầu như vậy
set -u
cd "$(dirname "$0")"
export CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" DIR="$PWD" TMP_SHOT="$(mktemp -d)"
trap 'rm -rf "$TMP_SHOT"' EXIT
mkdir -p anh ../../assets/nen             # nen: ảnh nhúng vào firmware
one() {
    # Chrome có thể ghi ảnh xong mà không thoát: có ảnh thì tự dừng nó
    local p="$TMP_SHOT/${1//\//_}" out pid page=mau.html size=720,720 to="$DIR/$1.png"
    case "$1" in nen/*) to="$DIR/../../assets/$1.png" ;; esac
    case "$2" in m=*) page=thiet-lap-cho.html ;; esac
    case "$1" in anh/3[1-9]*|anh/4*|nen/nl-*) page=nhac-loi.html ;; esac
    case "$1" in anh/4[3-9]*|nen/doi*) page=ba-man.html ;; esac
    case "$1" in anh/4[45]*) page=ghim.html ;; esac
    case "$1" in anh/4[7-9]*|anh/5*) page=thoi-tiet.html ;; esac
    case "$1" in anh/5[4-9]*|anh/6*|nen/hg-*) page=hen-gio.html ;; esac
    case "$1" in anh/6[2-9]*) page=loi-nhac.html ;; esac
    case "$1" in anh/7*) page=lich.html ;; esac
    case "$1" in anh/8*) page=he-thong.html ;; esac
    case "$1" in anh/9*|nen/bia*) page=kham-pha.html ;; esac
    case "$1" in anh/a*) page=loi-bai-hat.html ;; esac
    case "$1" in anh/c*) page=loa.html ;; esac
    case "$1" in anh/d[0-9]*) page=tin-tuc.html ;; esac
    case "$1" in anh/g*) page=viec-can-lam.html ;; esac
    case "$1" in anh/g1[0-9]*) page=mau.html ;; esac
    case "$1" in nen/rbt-*) page=ruong-bac-thang.html ;; esac
    case "$1" in anh/c11*) page=he-thong.html ;; esac
    case "$1" in nen/thuyen) size=90,90 ;; nen/hg-thuyen) size=132,132 ;; nen/nl-chuong) size=264,264 ;; nen/nl-dong-ho) size=250,250 ;; nen/nl-song1) size=720,30 ;; nen/nl-song2) size=720,26 ;; nen/doi1) size=720,206 ;; nen/doi2) size=220,76 ;; nen/bia-nho*) size=216,216 ;; nen/bia*) size=320,320 ;; esac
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
anh/01-chinh-chieu-mua canh=dusk
anh/02-chinh-ngay-nang canh=day
anh/03-chinh-dem canh=night
anh/04-chinh-khong-nhac canh=dusk&khongnhac
anh/05-chinh-chi-nhac canh=day&khongnhacnho&khonghen
anh/06-chinh-trong canh=night&khongnhac&khongnhacnho&khonghen
anh/07-chinh-tat-alexa canh=dusk&tatwake
anh/08-nhac man=music
anh/09-cai-dat man=set
anh/10-cai-dat-tat-alexa man=set&tatwake
anh/11-thoai-nghe thoai=listen
anh/12-thoai-nghi thoai=think
anh/13-tra-loi-thoi-tiet thoai=speak&cau=0
anh/14-tra-loi-hen-gio thoai=speak&cau=1
anh/15-tra-loi-am-luong thoai=speak&cau=2
anh/16-thoai-tren-nhac man=music&thoai=listen
anh/17-xin-chao m=chao
anh/18-chon-wifi m=wifi
anh/19-mat-khau m=pw
anh/20-sai-mat-khau m=pwsai
anh/21-dang-noi m=noi
anh/22-server m=server
anh/23-server-loi m=serversai
anh/24-ma-dang-ky m=ma
anh/25-xong m=xong
anh/26-cho-chieu m=cho_chieu
anh/27-cho-ngay m=cho_ngay
anh/28-cho-dem m=cho_dem
anh/29-cho-hen-gio m=cho_hen
anh/30-cho-nhac m=cho_nhac
anh/31-nhac m=nhac
anh/32-nhac-dai m=nhacdai
anh/33-nhac-da-qua m=nhacqua
anh/34-nhac-dem m=nhacdem
anh/35-het-gio m=hen
anh/36-cho-nhac-chua-xem m=chonhac
anh/37-loi-wifi m=wifi
anh/38-loi-server m=server
anh/39-loi-tu-choi m=tuchoi
anh/40-loi-bi-ngat m=dut
anh/41-loi-tren-nhac m=dutnhac
anh/42-loi-micro m=mic
anh/43-ung-dung p=2
anh/44-ghim m=xem
anh/44-ghim-sua m=sua
anh/44-ghim-bo m=bo
anh/45-chon-ghim m=them
anh/46-dang-vuot x=380
anh/47-thoi-tiet-ngay n=hcm&h=9
anh/48-thoi-tiet-sap-mua n=hcm&h=33
anh/49-thoi-tiet-dem n=hn&h=19
anh/50-thoi-tiet-keo-gio n=hn&h=9&k=8
anh/51-chon-noi noi
anh/52-thoi-tiet-chua-co chua
anh/53-thoi-tiet-dang-mua n=hue&h=39
anh/54-dat-gio dat=10
anh/55-dat-gio-lau dat=90
anh/56-dang-dem t=472,Luộc%20trứng
anh/57-phut-cuoi t=48,Luộc%20trứng
anh/58-tam-dung t=472,Luộc%20trứng&dung
anh/59-hai-hen-gio t=472,Luộc%20trứng;2110,Nướng%20bánh
anh/60-ba-hen-gio t=472,Luộc%20trứng;2110,Nướng%20bánh;5025,Giặt%20đồ
anh/61-tren-mot-gio t=5025,Giặt%20đồ
anh/62-loi-nhac n=4
anh/63-loi-nhac-sap-den n=4&gio=17:55
anh/64-loi-nhac-mo n=4&mo=1
anh/65-loi-nhac-vua-bo n=4&bo=1
anh/66-loi-nhac-mot-viec n=1&dai&mo=0
anh/67-loi-nhac-nhieu n=7&keo=276
anh/68-loi-nhac-dem n=4&gio=22:40
anh/69-loi-nhac-trong n=0
anh/70-lich-hom-nay d=2026-12-22
anh/71-lich-ram d=2026-12-23
anh/72-lich-tet d=2027-2-6
anh/73-lich-chu-nhat d=2026-12-13
anh/74-lich-dem d=2026-12-22&dem
anh/75-lich-thang thang
anh/76-lich-thang-tet thang&d=2027-2-6
anh/77-lich-thang-sau-tuan thang&d=2027-5-1
anh/78-lich-thang-nhuan d=2025-8-7
anh/80-he-thong tong
anh/81-he-thong-mang mo=0
anh/82-he-thong-tro-ly mo=1
anh/83-he-thong-man-hinh mo=2
anh/84-he-thong-noi-o mo=3
anh/85-he-thong-thiet-bi mo=4
anh/86-he-thong-dang-giu mo=4&nut=reset&giu=60
anh/87-he-thong-tat-alexa mo=1&tat
anh/88-cai-dat-nhanh nhanh
anh/90-kham-pha tab=0
anh/91-kham-pha-thinh-hanh tab=1&i=1
anh/92-kham-pha-nghe-si tab=2
anh/93-kham-pha-dang-keo tab=0&i=2.45
anh/94-kham-pha-khong-nhac tab=0&i=4&im
anh/95-danh-sach i=1&ds
anh/96-danh-sach-cuon i=1&ds&cuon=300
anh/97-danh-sach-nghe-si tab=2&i=1&ds&im
anh/98-nhac-co-danh-sach phat
anh/99-kham-pha-loi loi&im
anh/a1-loi at=65
anh/a2-loi-cau-dai at=80&mau=1
anh/a3-loi-dao-nhac at=50&mau=2
anh/a4-loi-dang-keo at=65&keo=300
anh/a5-loi-khong-moc at=100&tho&mau=3
anh/a6-nhac-co-loi phat&at=65
anh/c1-nut-loa m=nhac
anh/c2-dang-tim-loa m=tim
anh/c3-thay-loa m=thay
anh/c4-danh-sach-loa m=ds
anh/c5-dang-noi-loa m=noi
anh/c6-da-noi-loa m=xong
anh/c7-nhac-ra-loa m=nhacloa
anh/c8-noi-loa-hong m=hong
anh/c9-khong-thay-loa m=khong
anh/c10-mat-loa m=mat
anh/c12-chon-noi-phat m=chon
anh/c11-he-thong-loa mo=0&loa=JBL%20Flip%206
anh/d1-chong-bao p
anh/d2-mot-tin t=0
anh/d3-tieu-de-dai t=1&i=1
anh/d4-khong-anh t=2&i=2
anh/d5-dang-vuot t=0&x=-260
anh/d6-dang-nghe t=0&nghe
anh/d7-tin-dem dem
anh/d8-mot-tin-dem t=0&dem
anh/d9-sau-chu-de n=6&keo=300
anh/d10-dang-lay-tin tai
anh/d11-chua-lay-duoc loi
anh/d12-tin-cu cu&tat
anh/g1-viec-can-lam n=4&xong=2
anh/g2-viec-vua-xong n=4&xong=2&vua=1
anh/g3-viec-it n=2&xong=5
anh/g4-viec-mot-dai n=1&xong=0&dai
anh/g5-viec-nhieu n=7&xong=3&dai&keo=150
anh/g6-viec-da-xong n=4&xong=5&ds
anh/g7-viec-xong-het n=0&xong=5
anh/g8-viec-trong n=0&xong=0
anh/g9-viec-dem n=4&xong=2&dem
anh/g10-chinh-viec canh=dusk&viec=4&khongnhac&khongnhacnho&khonghen
anh/g11-chinh-viec-nhac canh=dusk&viec=4&khongnhacnho&khonghen
anh/g12-chinh-viec-loi-nhac canh=day&viec=4&khongnhac&khonghen
anh/g13-chinh-viec-hai-o canh=dusk&viec=4&khongnhac
anh/g14-chinh-viec-nhac-nhac canh=day&viec=4&khonghen
anh/g15-chinh-viec-du canh=dusk&viec=4
anh/do-chinh canh=dusk&tatwake&do
anh/do-nhac man=music&do
anh/do-cai-dat man=set&do
anh/do-thoai thoai=speak&cau=0&do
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
