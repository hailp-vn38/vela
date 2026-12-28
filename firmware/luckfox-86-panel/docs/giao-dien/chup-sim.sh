#!/bin/bash
# Chụp lại ảnh màn hình trong anh/ từ chính bản sim, để ảnh luôn giống panel. Cần macOS, bản sim đã dựng (scripts/build-sim.sh). Dùng:
#   docs/giao-dien/chup-sim.sh              tất cả, chừng ba phút
#   docs/giao-dien/chup-sim.sh 4            chỉ các ảnh có tên bắt đầu như vậy
#   docs/giao-dien/chup-sim.sh web          chỉ ảnh trang web (chup-web.mjs) và ảnh đo (kich-thuoc.html), cần Chrome
# Mỗi dòng ở cuối tệp: tên|giờ|VELA_DEMO|VELA_OPEN|chụp sau (ms)|VELA_TOUCH|thêm
#   giờ: "17:13" là ngày 22/12/2026, hoặc "2027-02-06 09:40"
#   thêm: @khóa=giá trị ghi sẵn vào bộ nhớ của panel, còn lại là biến môi trường; cách nhau bằng dấu cách
set -u
cd "$(dirname "$0")"
export DIR="$PWD" SIM="$PWD/../../build-sim/vela-panel" T="$(mktemp -d)" PORT=18600
python3 thoi-tiet-gia.py $PORT & METEO=$!
python3 ../../tests/mock_server.py $((PORT + 1)) >"$T/mock.log" 2>&1 & MOCK=$!
trap 'kill $METEO $MOCK; wait $METEO $MOCK 2>/dev/null; rm -rf "$T"' EXIT
cc -dynamiclib -O1 -o "$T/gio.dylib" gio-gia.c || exit 1
one() {
    local name when demo open ms touch more h k v e=() n=$((PORT + 10 + $1)) at pid
    IFS='|' read -r name when demo open ms touch more <<<"$2"
    h="$T/$name"; mkdir -p "$h"
    [ ${#when} -gt 5 ] || when="2026-12-22 $when"
    at=$(TZ=Asia/Ho_Chi_Minh date -j -f '%Y-%m-%d %H:%M:%S' "$when:05" +%s)
    for k in $more; do case "$k" in
        @album) mkdir -p "$h/.vela_album"; v=0; for f in ../../assets/nen/rbt-chieu-chinh.png thanh-pho/chieu.jpg ../../assets/nen/ngay.png; do v=$((v + 1))
            ffmpeg -nostdin -loglevel error -y -i $f -vf "crop=720:720:iw/2-360:0" -pix_fmt bgr24 -f rawvideo "$h/.vela_album/$v.bgr"; ffmpeg -nostdin -loglevel error -y -i $f -vf "crop=720:720:iw/2-360:0,scale=240:240" "$h/.vela_album/$v.jpg"; done ;;
        @*) v=${k#*=}; k=${k%%=*}; printf '%s' "${v//_/ }" >"$h/.vela_${k#@}" ;;
        *) e+=("$k") ;;
    esac; done
    [ -n "$demo" ] && e+=("VELA_DEMO=$demo")
    [ -n "$touch" ] && e+=("VELA_TOUCH=$touch")
    [ -n "$open" ] && e+=("VELA_OPEN=$open")
    env HOME="$h" TZ=Asia/Ho_Chi_Minh DYLD_INSERT_LIBRARIES="$T/gio.dylib" GIO=$at PANEL_WEB_PORT=$n SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy \
        VELA_MUSIC_PLAYER=/usr/bin/false VELA_METEO=127.0.0.1:$PORT VELA_SHOT="$h/a.raw" VELA_SHOT_MS="$ms" "${e[@]}" "$SIM" >"$h/log" 2>&1 & pid=$!
    for _ in $(seq $((ms / 200 + 60))); do kill -0 $pid 2>/dev/null || break; sleep 0.2; done
    kill -9 $pid 2>/dev/null
    if [ -s "$h/a.raw" ]; then ffmpeg -nostdin -loglevel error -y -f rawvideo -pix_fmt bgr0 -s 720x720 -i "$h/a.raw" -pix_fmt rgb24 -pred mixed "${RA:-$DIR/anh}/$name.png"; else echo "lỗi: $name"; tail -2 "$h/log"; fi
    rm -rf "$h"
}
export -f one
sed '1,/^exit$/d' chup-sim.sh | grep "^${1:-[a-z0-9]}" | awk '{ printf "%d%c%s%c", NR, 0, $0, 0 }' | xargs -0 -P 6 -n 2 bash -c 'one "$0" "$1"'
case "${1:-web}" in web) ;; *) exit ;; esac
RA="${RA:-$DIR/anh}"
# trang web: để bản sim chạy, đăng nhập bằng mã PIN cho sẵn
( export RA="$T"; one 900 "web|17:13|mua,nhac,viec,hengio,canlam42|home|24000||@web_pin=261085 @album" ) >/dev/null & WEB=$!
for _ in $(seq 40); do curl -so /dev/null "127.0.0.1:$((PORT + 910))/" && break; sleep 0.2; done
sleep 3; node chup-web.mjs "http://127.0.0.1:$((PORT + 910))/" "$(cat "$T/web/.vela_web_pin")" "$RA"
wait $WEB
for v in chinh:01-chinh-chieu-mua nhac:08-nhac thoai:13-tra-loi-thoi-tiet; do
    "${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" --headless=new --user-data-dir="$T/chrome" --hide-scrollbars --allow-file-access-from-files --window-size=720,720 \
        --screenshot="$RA/do-${v%%:*}.png" "file://$DIR/kich-thuoc.html?${v%%:*}=$RA/${v#*:}.png" >"$T/do.log" 2>&1 & c=$!
    for _ in $(seq 60); do grep -q "written to file" "$T/do.log" && break; sleep 0.2; done
    kill $c 2>/dev/null; wait $c 2>/dev/null
done
exit
# Màn chính
01-chinh-chieu-mua|17:13|mua,nhac,viec,hengio|home|2500||
02-chinh-ngay-nang|09:40|nang,nhac,viec,hengio|home|2500||
03-chinh-dem|23:05|nang,nhac,viec,hengio|home|2500||
04-chinh-khong-nhac|17:13|mua,viec,hengio,alexa|home|2500||
05-chinh-chi-nhac|09:40|nang,nhac|home|2500||
06-chinh-trong|23:05|nang,alexa|home|2500||
07-chinh-tat-alexa|17:13|mua,viec,hengio|home|2500||
08-nhac|17:13|mua,nhac|music|3000|1200:270,570|
11-thoai-nghe|17:13|mua,alexa,cau1|home|1500||
12-thoai-nghi|17:13|mua,alexa,cau1|home|2700||
13-tra-loi-thoi-tiet|17:13|mua,alexa,cau1|home|6500||
14-tra-loi-hen-gio|17:13|mua,alexa,cau2|home|6000||
15-tra-loi-am-luong|17:13|mua,alexa,cau3|home|5500||
16-thoai-tren-nhac|17:13|mua,nhac,cau1|music|1500||
17-xin-chao|19:30|||1500||
18-chon-wifi|19:30|||5000|800:360,657|
19-mat-khau|19:30|||8100|800:360,657 4500:360,425 5800:42,357 6000:113,357 6200:183,357 6400:254,357 6600:324,357 6800:395,357 7000:466,357 7200:536,357 7400:528,162|
20-sai-mat-khau|19:30|||11900|800:360,657 4500:360,425 5800:42,357 6000:42,357 6200:42,357 6400:42,357 6600:113,357 6800:113,357 7000:113,357 7200:113,357 7400:639,162|
21-dang-noi|19:30|||8700|800:360,657 4500:360,425 5800:42,357 6000:113,357 6200:183,357 6400:254,357 6600:324,357 6800:395,357 7000:466,357 7200:536,357 7400:639,162|
22-server|19:30|||8500|800:360,657 4500:360,320 5800:102,315 6000:468,534 6200:285,315 6400:102,645 6600:102,315 6800:468,426 7000:285,534 7200:102,645 7400:102,315 7600:102,645 7800:102,315 8000:285,645|
25-xong|19:30|||17800|800:360,657 4500:360,320 5800:102,315 6000:285,315 6200:102,534 6400:102,645 6600:285,645 6800:102,645 7000:285,645 7200:102,645 7400:102,315 7600:468,645 7800:102,315 8000:285,534 8200:468,426 8400:285,645 8600:102,315 8800:615,588|VELA_DEVICE_ID=claim
24-ma-dang-ky|19:30|||12300|800:360,657 4500:360,320 5800:102,315 6000:285,315 6200:102,534 6400:102,645 6600:285,645 6800:102,645 7000:285,645 7200:102,645 7400:102,315 7600:468,645 7800:102,315 8000:285,534 8200:468,426 8400:285,645 8600:102,315 8800:615,588|VELA_DEVICE_ID=code
23-server-loi|19:30|||11000|800:360,657 4500:360,320 5800:102,315 6000:285,315 6200:102,534 6400:102,645 6600:285,645 6800:102,645 7000:285,645 7200:102,645 7400:102,315 7600:468,645 7800:102,315 8000:615,588|
26-cho-chieu|17:13|mua,viec|home|6000|800:360,60>360,560 2200:530,320|
27-cho-ngay|09:40|nang|home|6000|800:360,60>360,560 2200:530,320|
28-cho-dem|23:05|nang|home|6000|800:360,60>360,560 2200:530,320|
29-cho-hen-gio|17:13|mua,hengio|home|6000|800:360,60>360,560 2200:530,320|
30-cho-nhac|17:13|mua,nhac|home|6000|800:360,60>360,560 2200:530,320|
31-nhac|17:13|nang,nhac,reo|home|1500||
32-nhac-dai|17:13|nang,nhac,reodai|home|1500||
33-nhac-da-qua|17:48|nang,toigio|home|15000||GIO_NHAY=14:720
34-nhac-dem|23:30|nang,toigio|home|5000||
35-het-gio|17:13|nang,hetgio|home|5000||
36-cho-nhac-chua-xem|18:35|mua,toigio|home|40000||@idle_seconds=15 GIO_NHAY=25:720
37-loi-wifi|17:13|mua,loi1|home|2500||
38-loi-server|17:13|mua,loi2|home|2500||@voice_server=192.168.1.10:8000
39-loi-tu-choi|17:13|mua,loi3|home|2500||
40-loi-bi-ngat|17:13|mua,loi6|home|2500||
41-loi-tren-nhac|17:13|mua,nhac,loi6|music|2500||
42-loi-micro|17:13|mua,loi7|home|2500||
43-ung-dung|17:13|mua,nhac,viec,hengio,tin,canlam42|apps|2500||
44-ghim|17:13|mua,nhac|pins|2500||
44-ghim-sua|17:13|mua,nhac|pins|2500|800:600,610+900|
44-ghim-bo|17:13|mua,nhac|pins|3500|800:600,610+900 2500:560,600|
45-chon-ghim|17:13|mua,nhac|pins|3000|800:617,437|
46-dang-vuot|17:13|mua,nhac,viec|home|2500|800:200,330>580,330+9000|
47-canh-ruong-ghim|09:40|nang,nhac|pins|2500||@theme=1
47-canh-ruong|09:40|nang,nhac,viec,hengio|home|2500||@theme=1
47-canh-ruong-ung-dung|09:40|nang,nhac,viec,hengio,canlam42|apps|2500||@theme=1
47-canh-pho-ghim|17:13|nang,nhac|pins|2500||@theme=2
47-canh-pho|17:13|nang,nhac,viec,hengio|home|2500||@theme=2
47-canh-pho-ung-dung|17:13|nang,nhac,viec,hengio,canlam42|apps|2500||@theme=2
47-ruong-cai-dat|09:40|nang|settings|2000||@theme=1
47-ruong-hen-gio|09:40|nang,hengio|timer|2000||@theme=1
47-ruong-loi-nhac|09:40|nang,viec4|reminder|2000||@theme=1
47-ruong-nhac|09:40|nang,nhac|music|3000|1200:270,570|@theme=1
47-pho-cai-dat|17:13|nang|settings|2000||@theme=2
47-pho-hen-gio|17:13|nang,hengio|timer|2000||@theme=2
47-pho-loi-nhac|17:13|nang,viec4|reminder|2000||@theme=2
47-pho-nhac|17:13|nang,nhac|music|3000|1200:270,570|@theme=2
47-ruong-bao-thuc|06:30|nang,baothuc|home|36000||@theme=1
47-ruong-ban-tin|06:45|mua,viec|briefing|2500||@theme=1
47-ruong-tim-nhac|09:40|nang|music-search|2600|1000:100,460 1300:200,460 1600:300,460|@theme=1
47-ruong-chon-noi|09:40|nang|place|2000||@theme=1
47-pho-bao-thuc|06:30|nang,baothuc|home|36000||@theme=2
47-pho-ban-tin|06:45|mua,viec|briefing|2500||@theme=2
47-pho-tim-nhac|17:13|nang|music-search|2600|1000:100,460 1300:200,460 1600:300,460|@theme=2
47-pho-chon-noi|17:13|nang|place|2000||@theme=2
47-ruong-xin-chao|09:40|||4000||@theme=1
47-ruong-dang-noi|09:40|||9200|800:360,657 4500:360,425 5800:42,357 6000:113,357 6200:183,357 6400:254,357 6600:324,357 6800:395,357 7000:466,357 7200:536,357 7400:639,162|@theme=1
47-ruong-server|09:40|||8500|800:360,657 4500:360,320 5800:102,315 6000:468,534 6200:285,315 6400:102,645 6600:102,315 6800:468,426 7000:285,534 7200:102,645 7400:102,315 7600:102,645 7800:102,315 8000:285,645|@theme=1
47-ruong-trang-web|09:40|nang|web|2500||@theme=1 @web_pin=261085
47-pho-xin-chao|17:13|||4000||@theme=2
47-pho-dang-noi|17:13|||9200|800:360,657 4500:360,425 5800:42,357 6000:113,357 6200:183,357 6400:254,357 6600:324,357 6800:395,357 7000:466,357 7200:536,357 7400:639,162|@theme=2
47-pho-server|17:13|||8500|800:360,657 4500:360,320 5800:102,315 6000:468,534 6200:285,315 6400:102,645 6600:102,315 6800:468,426 7000:285,534 7200:102,645 7400:102,315 7600:102,645 7800:102,315 8000:285,645|@theme=2
47-pho-trang-web|17:13|nang|web|2500||@theme=2 @web_pin=261085
47-ruong-loi-wifi|09:40|nang,loi1|home|2500||@theme=1
47-ruong-loi-loa|09:40|nang,nhac,loamat|music|5500||@theme=1
47-ruong-khung-anh|09:40|nang,viec|home|7500|800:360,60>360,560 2200:530,320|@album @theme=1
47-ruong-khung-anh-slogan|09:40|nang|home|7500|800:360,60>360,560 2200:530,320|@album @theme=1 @slogan=Sống_chậm_lại_một_chút
47-pho-loi-wifi|17:13|nang,loi1|home|2500||@theme=2
47-pho-loi-loa|17:13|nang,nhac,loamat|music|5500||@theme=2
47-pho-khung-anh|17:13|nang,viec|home|7500|800:360,60>360,560 2200:530,320|@album @theme=2
47-pho-khung-anh-slogan|17:13|nang|home|7500|800:360,60>360,560 2200:530,320|@album @theme=2 @slogan=Sống_chậm_lại_một_chút
48-thoi-tiet-sap-mua|09:40||weather|4000||@place=21.03_105.85_Hà_Nội
49-thoi-tiet-dem|20:10||weather|4000||@place=21.03_105.85_Hà_Nội
50-thoi-tiet-keo-gio|09:40||weather|4500|3000:60,400>300,400+9000|@place=21.03_105.85_Hà_Nội
51-chon-noi|17:13|mua|place|2000||
52-thoi-tiet-chua-co|09:40||weather|4000||@place=21.03_105.85_Hà_Nội VELA_METEO=127.0.0.1:1
53-thoi-tiet-dang-mua|16:20||weather|4000||@place=21.03_105.85_Hà_Nội
54-dat-gio|17:13|mua|timer|2000||
55-dat-gio-lau|17:13|mua|timer|2500|800:360,420>360,178|
56-dang-dem|17:13|mua,hengio|timer|2000||
57-phut-cuoi|17:13|mua,hengio|timer|16000|800:360,450>360,640|
58-tam-dung|17:13|mua,hengio|timer|2500|1000:590,657|
59-hai-hen-gio|17:13|mua,hengio2|timer|2000||
60-ba-hen-gio|17:13|mua,hengio3|timer|2000||
61-tren-mot-gio|17:13|mua,hengio3|timer|3500|1000:600,300|
62-loi-nhac|17:13|mua,viec4|reminder|2000||
63-loi-nhac-sap-den|17:55|mua,viec4|reminder|2000||
64-loi-nhac-mo|17:13|mua,viec4|reminder|2500|800:360,430|
65-loi-nhac-vua-bo|17:13|mua,viec4|reminder|3500|800:360,430 2200:535,440|
66-loi-nhac-mot-viec|17:13|mua,viec1|reminder|2000||
67-loi-nhac-nhieu|17:13|mua,viec7|reminder|3500|800:360,600>360,250|
68-loi-nhac-dem|22:40|nang,viec4|reminder|2000||
69-loi-nhac-trong|17:13|mua|reminder|2000||
70-lich-hom-nay|17:13|mua|calendar|2000||
72-lich-tet|17:13|mua|calendar|8000|800:655,50 2200:620,400>120,400 3700:620,400>120,400 5500:560,205|
74-lich-dem|20:13|mua|calendar|2000||
75-lich-thang|17:13|mua|calendar|2500|800:655,50|
76-lich-thang-tet|17:13|mua|calendar|5500|800:655,50 2200:620,400>120,400 3700:620,400>120,400|
77-lich-thang-sau-tuan|17:13|mua|calendar|10500|800:655,50 2200:620,400>120,400 3700:620,400>120,400 5200:620,400>120,400 6700:620,400>120,400 8200:620,400>120,400|
80-cai-dat|17:13|mua|settings|2000||
81-cai-dat-mang|17:13|mua|settings|2500|800:360,150|
82-cai-dat-am-thanh|17:13|mua|settings|2500|800:360,226|
83-cai-dat-tro-ly|17:13|mua|settings|2500|800:360,302|
84-cai-dat-khong-lam-phien|17:13|mua|settings|2500|800:360,378|
85-cai-dat-man-hinh|17:13|mua|settings|2500|800:360,454|
86-cai-dat-man-cho|17:13|mua|settings|2500|800:360,530|
87-cai-dat-noi-o|17:13|mua|settings|2500|800:360,606|
88-cai-dat-thiet-bi|17:13|mua|settings|2500|800:360,682|
89-canh-nen|17:13|mua|settings|4000|800:360,454 2200:180,560|
89-vuot-hai-ngon|17:13|mua|settings|4000|800:360,454 2200:540,560|
89-chon-ung-dung|17:13|mua|settings|5500|800:360,454 2200:540,560 3600:360,200|
90-kham-pha|17:13|mua,nhac|music-explore|2500||
91-kham-pha-thinh-hanh|17:13|mua,nhac|music-explore|4000|800:250,130 2200:500,350>180,350|
92-kham-pha-nghe-si|17:13|mua,nhac|music-explore|3000|800:430,130|
93-kham-pha-dang-keo|17:13|mua,nhac|music-explore|3000|1000:600,350>380,350+9000|
94-kham-pha-khong-nhac|17:13|mua|music-explore|2500||
95-danh-sach|17:13|mua,nhac|music-explore|5500|800:500,350>180,350 2800:200,350|
96-danh-sach-cuon|17:13|mua,nhac|music-explore|6500|800:500,350>180,350 2800:200,350 4300:360,600>360,300|
97-danh-sach-nghe-si|17:13|mua|music-explore|6500|800:430,130 2200:500,350>180,350 4000:200,350|
98-nhac-co-danh-sach|17:13|mua,nhac|music-explore|7000|800:500,350>180,350 2800:200,350 4500:300,680|
99-kham-pha-loi|17:13||music-explore|4000||
a1-loi|17:13|mua,nhac|music-lyrics|3000|1000:200,608|
a2-loi-cau-dai|17:13|mua,nhac|music-lyrics|3000|1000:235,608|
a3-loi-dao-nhac|17:13|mua,nhac|music-lyrics|3000|1000:160,608|
a4-loi-dang-keo|17:13|mua,nhac|music-lyrics|3500|1000:200,608 2300:360,450>360,300|
a5-loi-khong-moc|17:13|mua,nhac|music-lyrics|4000|1000:470,660 2500:300,608|
b1-bao-thuc|06:30|mua,baothuc|home|28000||
b2-ban-tin|06:45|mua,viec|briefing|2500||
c1-nut-loa|17:13|mua,nhac|music|2500||
c2-dang-tim-loa|17:13|mua,nhac|speaker|1200||
c3-thay-loa|17:13|mua,nhac|speaker|12000||
c4-danh-sach-loa|17:13|mua,nhac|speaker|8500|7000:560,50|
c5-dang-noi-loa|17:13|mua,nhac|speaker|8000|7000:195,530|
c6-da-noi-loa|17:13|mua,nhac,loa|speaker|3000||
c7-nhac-ra-loa|17:13|mua,nhac,loa|music|3000||
c8-noi-loa-hong|17:13|mua,nhac|speaker|13000|7000:560,530|
c9-khong-thay-loa|17:13|mua,nhac,loakhong|speaker|16000||
c10-mat-loa|17:13|mua,nhac,loamat|music|5500||
c11-cai-dat-loa|17:13|mua,nhac,loa|settings|2500|800:360,226|
c12-chon-noi-phat|17:13|mua,nhac,loa|music|4000|1500:290,370|
d1-chong-bao|17:13|nang,tin|news|2500||
d2-mot-tin|17:13|nang,tinx00|news|2500||
d3-tieu-de-dai|17:13|nang,tinx11|news|2500||
d4-khong-anh|17:13|nang,tinx01|news|2500||
d5-dang-vuot|17:13|nang,tinx00|news|2500|1200:600,450>340,450+9000|
d6-dang-nghe|17:13|nang,tinx00|news|4000|1500:667,53|
d7-tin-dem|23:05|nang,tin|news|2500||
d8-mot-tin-dem|23:05|nang,tinx00|news|2500||
d10-dang-lay-tin|17:13||news|2500||@voice_server=127.0.0.1:18602
d11-chua-lay-duoc|17:13||news|4000||@voice_server=127.0.0.1:1
d12-tin-cu|17:13|nang,tin|apps|5000|2500:95,520|GIO_NHAY=1:86400
e2-trang-web|17:13|mua|web|2500||@web_pin=261085
e3-album-dang-vuot|17:13|mua|album|3500|1800:600,450>300,450+9000|@album
e4-pho-tam-nha|17:13|mua,nhac,viec,hengio,canlam42|apps|2500||
e5-album-trong|17:13|mua|album|2000||
e6-cho-khung-anh|17:13|mua,viec|home|7500|800:360,60>360,560 2200:530,320|@album
e9-album-chon-anh|17:13|mua|album|3500|1800:360,650|@album
f1-1-man-chinh|17:13|nang,nhac|home|2500||
f1-2-dang-keo|17:13|nang,nhac|home|2500|1000:360,60>360,330+9000|
f1-3-da-mo|17:13|nang,nhac|home|3000|1000:360,60>360,560|
f1-4-tren-nhac|17:13|nang,nhac|music|3000|1000:360,10>360,560|
g1-viec-can-lam|17:13|mua,canlam42|todo|2000||
g2-viec-vua-xong|17:13|mua,canlam42|todo|2500|1000:360,290|
g3-viec-it|17:13|mua,canlam25|todo|2000||
g4-viec-mot-dai|17:13|mua,canlam10|todo|2000||
g5-viec-nhieu|17:13|mua,canlam73|todo|3500|1000:360,500>360,350|
g6-viec-da-xong|17:13|mua,canlam45|todo|3000|1000:360,680|
g7-viec-xong-het|17:13|mua,canlam05|todo|2000||
g8-viec-trong|17:13|mua,canlam00|todo|2000||
g9-viec-dem|23:05|mua,canlam42|todo|2000||
g10-chinh-viec|17:13|mua,canlam42,alexa|home|2500||
g11-chinh-viec-nhac|17:13|mua,canlam42,nhac|home|2500||
g12-chinh-viec-loi-nhac|09:40|nang,canlam42,viec,alexa|home|2500||
g13-chinh-viec-hai-o|17:13|mua,canlam42,viec,hengio,alexa|home|2500||
g14-chinh-viec-nhac-nhac|09:40|nang,canlam42,nhac,viec|home|2500||
g15-chinh-viec-du|17:13|mua,canlam42,nhac,viec,hengio|home|2500||
