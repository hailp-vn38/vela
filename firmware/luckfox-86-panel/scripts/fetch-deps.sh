#!/bin/sh
# Tải LVGL, Opus, TFLite Micro, bộ trích đặc trưng tiếng nói và CivetWeb vào third_party/, ghim theo commit. Chạy lại nhiều lần không sao.
set -e
cd "$(dirname "$0")/../third_party"

fetch() { # <thư mục> <url> <commit>
  if [ "$(git -C "$1" rev-parse HEAD 2>/dev/null)" = "$3" ] && [ -f "$1/CMakeLists.txt" ]; then return; fi
  mkdir -p "$1"
  [ -d "$1/.git" ] || git init -q "$1"
  git -C "$1" fetch -q --depth 1 "$2" "$3"
  git -C "$1" checkout -q --force FETCH_HEAD
  echo "$1: $3"
}

fetch lvgl https://github.com/lvgl/lvgl.git 933b2352bfec08b231e289546286aa0ef63d5ef8 &   # release/v9.2
p1=$!
fetch opus https://github.com/xiph/opus.git ddbe48383984d56acd9e1ab6a090c54ca6b735a6 &   # v1.5.2
p2=$!
fetch tflite-micro https://github.com/espressif/esp-tflite-micro.git 131773e66a9860ae88a32bde952676af4615f338 &   # bản đủ thư viện phụ, chỉ dùng kernel C++ thuần
p3=$!
fetch micro-speech-features https://github.com/kahrendt/ESPMicroSpeechFeatures.git 6dcffa1f66a76b385276f01e08061298702e59df &
p4=$!
fetch civetweb https://github.com/civetweb/civetweb.git 3309a6cac05335aa4371a0c3750b42fbe05d3cb4 &   # sau v1.16: bản đó còn lỗi tràn bộ nhớ khi đọc URI
p5=$!
wait $p1
wait $p2
wait $p3
wait $p4
wait $p5
