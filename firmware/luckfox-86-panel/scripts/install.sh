#!/bin/sh
# Cài giao diện làm mặc định lúc khởi động: /usr/bin/t_s + /etc/init.d/S99lvgl (vòng giám sát:
# chạy t_s nếu có, không thì 86UI_demo của nhà sản xuất; app crash thì tự chạy lại).
#
#   install.sh                      cài qua ADB (cáp USB)
#   install.sh --ssh 192.168.1.50   cài qua SSH (root@IP, cùng mạng Wi-Fi/LAN)
#   install.sh --remove             gỡ t_s, bo chạy lại 86UI_demo (vẫn giữ vòng giám sát)
#   install.sh --restore-factory    gỡ t_s và trả /etc/init.d/S99lvgl về bản xuất xưởng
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
  run 'rm -f /usr/bin/t_s && sync
    if grep -q supervise /etc/init.d/S99lvgl 2>/dev/null; then /etc/init.d/S99lvgl restart; else killall t_s 2>/dev/null; /etc/init.d/S99lvgl start; fi
    echo "Đã xóa /usr/bin/t_s, bo chạy lại 86UI_demo"'
  exit 0 ;;
factory)
  push "$DIR/S99lvgl.factory" /etc/init.d/S99lvgl.new
  run '[ -x /etc/init.d/S99lvgl ] && /etc/init.d/S99lvgl stop 2>/dev/null
    killall t_s 2>/dev/null; rm -f /usr/bin/t_s
    chmod 755 /etc/init.d/S99lvgl.new && mv /etc/init.d/S99lvgl.new /etc/init.d/S99lvgl && sync
    sleep 0.5; killall aplay 2>/dev/null
    start-stop-daemon -S -q -b -x /usr/bin/86UI_demo   # chạy ngay, tách khỏi phiên (lần boot sau S99lvgl gốc tự chạy)
    echo "Đã trả về giao diện xuất xưởng (86UI_demo). Cấu hình trong /data vẫn giữ."'
  exit 0 ;;
esac

BIN=$DIR/../build-board/vela-panel
[ -f "$BIN" ] || { echo "Không thấy $BIN: chạy scripts/build-board.sh trước"; exit 1; }
echo "Cài $BIN -> ${HOST:-bo qua ADB}"
push "$BIN" /usr/bin/t_s.new
if [ -f "$DIR/../build-board/music-player" ]; then
  push "$DIR/../build-board/music-player" /usr/bin/music-player.new
  run 'chmod 755 /usr/bin/music-player.new && mv /usr/bin/music-player.new /usr/bin/music-player'
else
  echo "Chưa có build-board/music-player: panel sẽ không phát được nhạc (scripts/build-music.sh)"
fi
push "$DIR/S99lvgl" /etc/init.d/S99lvgl.new
run 'chmod 755 /usr/bin/t_s.new /etc/init.d/S99lvgl.new
  [ -x /etc/init.d/S99lvgl ] && /etc/init.d/S99lvgl stop 2>/dev/null
  killall t_s 86UI_demo 2>/dev/null; sleep 0.5; killall aplay 2>/dev/null
  mv /usr/bin/t_s.new /usr/bin/t_s
  [ -f /etc/S99lvgl.v1.bak ] || cp -p /etc/init.d/S99lvgl /etc/S99lvgl.v1.bak   # bản init trước lần cài đầu
  mv /etc/init.d/S99lvgl.new /etc/init.d/S99lvgl && sync
  /etc/init.d/S99lvgl start
  sleep 1.5; echo "Đã cài và chạy /usr/bin/t_s (pid $(pidof t_s)), giám sát pid $(cat /var/run/lvgl-supervise.pid 2>/dev/null)"'
