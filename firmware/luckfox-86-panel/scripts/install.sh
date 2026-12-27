#!/bin/sh
# Cài giao diện làm mặc định lúc khởi động: /usr/lib/vela/<mã bản build>/ + /etc/init.d/S99lvgl (vòng giám sát:
# app crash thì tự chạy lại; chưa cài bản nào thì chạy 86UI_demo của nhà sản xuất). Từ lần cài này panel tự cập nhật được qua mạng.
#
#   install.sh                      cài qua ADB (cáp USB)
#   install.sh --ssh 192.168.1.50   cài qua SSH (root@IP, cùng mạng Wi-Fi/LAN)
#   install.sh --remove             gỡ giao diện, bo chạy lại 86UI_demo (vẫn giữ vòng giám sát)
#   install.sh --restore-factory    gỡ giao diện và trả /etc/init.d/S99lvgl về bản xuất xưởng
#   (--ssh dùng chung được với --remove / --restore-factory)
#
# Cài bản ../build-board/vela-panel (scripts/build-board.sh), kèm music-player nếu đã build (scripts/build-music.sh). Không xóa 86UI_demo và cấu hình trong /data.
# Dựa trên ui/scripts/install.sh của luckfox-86-panel-ui (MIT).
set -e
DIR=$(cd "$(dirname "$0")" && pwd)
MODE=install HOST=
while [ $# -gt 0 ]; do
  case "$1" in
    --ssh) HOST=$2; shift 2 ;;
    --remove) MODE=remove; shift ;;
    --restore-factory) MODE=factory; shift ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "Tham số lạ: $1 (xem $0 --help)"; exit 1 ;;
  esac
done
case "$HOST" in ''|*@*) ;; *) HOST="root@$HOST" ;; esac

if [ -n "$HOST" ]; then
  push() { scp -q "$1" "$HOST:$2"; }
  run()  { ssh "$HOST" "$1"; }
else
  command -v adb >/dev/null || { echo "Chưa có adb. Cài adb hoặc dùng --ssh <IP bo>"; exit 1; }
  [ "$(adb get-state 2>/dev/null)" = device ] || { echo "Không thấy bo qua ADB (adb devices). Cắm cáp USB hoặc dùng --ssh <IP bo>"; exit 1; }
  push() { adb push "$1" "$2" >/dev/null 2>&1; }
  run()  { adb shell "$1"; }
fi

case $MODE in
remove)
  run 'rm -rf /usr/lib/vela /usr/bin/t_s && sync
    if grep -q supervise /etc/init.d/S99lvgl 2>/dev/null; then /etc/init.d/S99lvgl restart; else killall vela-panel t_s 2>/dev/null; /etc/init.d/S99lvgl start; fi
    echo "Đã gỡ giao diện, bo chạy lại 86UI_demo"'
  exit 0 ;;
factory)
  push "$DIR/S99lvgl.factory" /etc/init.d/S99lvgl.new
  run '[ -x /etc/init.d/S99lvgl ] && /etc/init.d/S99lvgl stop 2>/dev/null
    killall vela-panel t_s 2>/dev/null; rm -rf /usr/lib/vela /usr/bin/t_s
    chmod 755 /etc/init.d/S99lvgl.new && mv /etc/init.d/S99lvgl.new /etc/init.d/S99lvgl && sync
    sleep 0.5; killall aplay 2>/dev/null
    start-stop-daemon -S -q -b -x /usr/bin/86UI_demo   # chạy ngay, tách khỏi phiên (lần boot sau S99lvgl gốc tự chạy)
    echo "Đã trả về giao diện xuất xưởng (86UI_demo). Cấu hình trong /data vẫn giữ."'
  exit 0 ;;
esac

OUT=$DIR/../build-board
[ -f "$OUT/vela-panel" ] || { echo "Không thấy $OUT/vela-panel: chạy scripts/build-board.sh trước"; exit 1; }
ID=$("$DIR/build-id.sh" "$OUT")
NEW=/usr/lib/vela/new                          # đổi tên thành mã bản build khi đã chép đủ
echo "Cài bản $(echo "$ID" | cut -c1-12) -> ${HOST:-bo qua ADB}"
run "rm -rf $NEW && mkdir -p $NEW"
push "$OUT/vela-panel" $NEW/vela-panel
if [ -f "$OUT/music-player" ]; then
  push "$OUT/music-player" $NEW/music-player
else
  echo "Chưa có build-board/music-player: panel sẽ không phát được nhạc (scripts/build-music.sh)"
fi
push "$DIR/S99lvgl" /etc/init.d/S99lvgl.new
run "ID=$ID"'
  set -e
  cd /usr/lib/vela
  chmod 755 new new/* /etc/init.d/S99lvgl.new
  trap "/etc/init.d/S99lvgl start" EXIT                                    # hỏng giữa chừng thì vẫn chạy lại giao diện
  [ ! -x /etc/init.d/S99lvgl ] || /etc/init.d/S99lvgl stop 2>/dev/null || true
  killall vela-panel t_s 86UI_demo 2>/dev/null || true
  sleep 0.5; killall aplay 2>/dev/null || true
  rm -f trial staged previous
  if cmp -s new/vela-panel "$ID/vela-panel" && { [ ! -f new/music-player ] || cmp -s new/music-player "$ID/music-player"; }; then rm -rf new                 # cài lại đúng bản đang có
  else rm -rf "$ID"; mv new "$ID"; fi
  sync; echo "$ID" > current.tmp; sync; mv current.tmp current; sync
  for d in *; do if [ -d "$d" ] && [ "$d" != "$ID" ]; then rm -rf "$d"; fi; done
  rm -f /usr/bin/t_s /usr/bin/music-player                                  # chỗ của cách cài cũ
  [ -f /etc/S99lvgl.v1.bak ] || cp -p /etc/init.d/S99lvgl /etc/S99lvgl.v1.bak   # bản init trước lần cài đầu
  mv /etc/init.d/S99lvgl.new /etc/init.d/S99lvgl; sync
  trap - EXIT
  /etc/init.d/S99lvgl start
  sleep 1.5; echo "Đã cài và chạy vela-panel (pid $(pidof vela-panel)), giám sát pid $(cat /var/run/lvgl-supervise.pid 2>/dev/null)"'
