cmake_minimum_required(VERSION 3.16)
project(vela-panel C CXX)

set(PLATFORM "sim" CACHE STRING "sim (máy tính/SDL2), board (Luckfox) hoặc test (lõi thoại, không giao diện)")
set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release)
endif()

set(OPUS_INSTALL_PKG_CONFIG_MODULE OFF)
set(OPUS_BUILD_SHARED_LIBRARY OFF)
if(PLATFORM STREQUAL "board")
  set(OPUS_PRESUME_NEON ON CACHE BOOL "" FORCE)           # Cortex-A7 của RV1106 luôn có NEON
endif()
add_subdirectory(third_party/opus EXCLUDE_FROM_ALL)
target_compile_options(opus PRIVATE -w)
find_package(Threads REQUIRED)

set(CORE_SRC src/net/tcp.c src/net/http.c src/net/ws.c src/net/weather.c src/net/news.c src/net/device.c src/net/sha256.c src/net/update.c src/net/web.c src/net/web_album.c src/net/web_place.c src/net/web_music.c src/audio/mic.c src/audio/speaker.c src/audio/player.c src/audio/player_bin.c src/audio/music_catalog.c src/audio/song_lyrics.c src/audio/chime.c
  src/voice/protocol.c src/voice/model.c src/voice/mcp.c src/voice/session.c src/voice/voice.c src/voice/voice_demo.c src/platform/storage.c src/platform/quiet.c src/platform/log.c src/platform/mono.c src/platform/utf8.c src/platform/lang.c src/platform/lang_en.c
  src/panel/reminder.c src/panel/todo.c src/panel/countdown.c src/panel/lunar.c src/panel/briefing.c src/panel/pin_grid.c src/panel/album.c src/panel/scenery.c src/panel/slogan.c src/panel/web_action.c)
set(WARN -Wall -Wextra -Wno-format-truncation -Wno-missing-field-initializers)
set_source_files_properties(${CORE_SRC} PROPERTIES COMPILE_OPTIONS "${WARN}")
if(PLATFORM STREQUAL "sim")
  set_property(SOURCE src/audio/player_bin.c APPEND PROPERTY COMPILE_DEFINITIONS "MUSIC_PLAYER_BIN=\"${CMAKE_CURRENT_BINARY_DIR}/music-player\"")
endif()
# Trang web của panel, nhúng thành mảng C
set(WEB_C ${CMAKE_CURRENT_BINARY_DIR}/web_pages.c)
file(WRITE ${WEB_C} "#include <stddef.h>\n")
foreach(pair "web_html:index.html" "web_js:app.js" "web_en:en.js" "web_css:style.css")
  string(REPLACE ":" ";" pair ${pair})
  list(GET pair 0 name)
  list(GET pair 1 file)
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/assets/web/${file})
  file(READ assets/web/${file} hex HEX)
  string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," bytes "${hex}")
  file(APPEND ${WEB_C} "const unsigned char ${name}_data[] = {${bytes}};\nconst size_t ${name}_size = sizeof(${name}_data);\n")
endforeach()
add_library(civetweb STATIC third_party/civetweb/src/civetweb.c)
target_include_directories(civetweb PUBLIC third_party/civetweb/include)
target_compile_definitions(civetweb PRIVATE NO_SSL NO_CGI NO_FILES NO_CACHING)     # chỉ cần phần HTTP
target_compile_options(civetweb PRIVATE -w)

add_library(core STATIC ${CORE_SRC} ${WEB_C} third_party/cjson/cJSON.c)
target_include_directories(core PUBLIC src/net src/audio src/voice src/platform src/panel third_party/cjson)
target_link_libraries(core PUBLIC opus Threads::Threads m PRIVATE civetweb)
target_compile_definitions(core PUBLIC _GNU_SOURCE _FILE_OFFSET_BITS=64)      # ARM 32 bit: thiếu thì readdir, stat trên ext4 có thể báo tràn và coi thư mục là rỗng
set(UI_DIRS src/ui/shell src/ui/parts src/ui/home src/ui/talk src/ui/music src/ui/news src/ui/album src/ui/weather src/ui/clock src/ui/todo src/ui/settings src/ui/demo)

# Từ đánh thức: TFLite Micro (kernel C++ thuần, không dùng esp_nn) + bộ trích đặc trưng + model nhúng vào binary
set(TFLM ${CMAKE_CURRENT_SOURCE_DIR}/third_party/tflite-micro)
set(FEAT ${CMAKE_CURRENT_SOURCE_DIR}/third_party/micro-speech-features)
file(GLOB TFLM_SRC ${TFLM}/tensorflow/lite/micro/*.cc
  ${TFLM}/tensorflow/lite/micro/kernels/internal/*.cc ${TFLM}/tensorflow/lite/micro/memory_planner/*.cc
  ${TFLM}/tensorflow/lite/micro/arena_allocator/*.cc ${FEAT}/src/*.c)
list(FILTER TFLM_SRC EXCLUDE REGEX "test_helper|mock_micro|fake_micro|kernel_runner")
set(KERNELS kernel_util call_once var_handle read_variable assign_variable reshape reshape_common
  strided_slice strided_slice_common concatenation split_v conv conv_common depthwise_conv depthwise_conv_common
  fully_connected fully_connected_common logistic logistic_common quantize quantize_common)   # phép toán model dùng
list(TRANSFORM KERNELS PREPEND ${TFLM}/tensorflow/lite/micro/kernels/)
list(TRANSFORM KERNELS APPEND .cc)
add_library(tflm STATIC ${TFLM_SRC} ${KERNELS})
target_include_directories(tflm PUBLIC ${TFLM} ${TFLM}/third_party/flatbuffers/include ${TFLM}/third_party/gemmlowp
  ${TFLM}/third_party/ruy ${FEAT}/include PRIVATE ${FEAT}/src)
target_compile_definitions(tflm PUBLIC TF_LITE_STATIC_MEMORY TF_LITE_DISABLE_X86_NEON)
target_compile_options(tflm PRIVATE -w PUBLIC $<$<COMPILE_LANGUAGE:CXX>:-fno-rtti -fno-exceptions -fno-threadsafe-statics>)

set(WAKE_C ${CMAKE_CURRENT_BINARY_DIR}/wake_model.c)
set(WAKE_MODEL ${CMAKE_CURRENT_SOURCE_DIR}/models/alexa.tflite)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${WAKE_MODEL})
file(READ ${WAKE_MODEL} hex HEX)
string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," bytes "${hex}")
file(WRITE ${WAKE_C} "_Alignas(16) const unsigned char wake_model_data[] = {${bytes}};\n")
add_library(wake_word STATIC src/audio/wake_word.cc ${WAKE_C})
target_include_directories(wake_word PUBLIC src/audio)
target_link_libraries(wake_word PRIVATE tflm)

if(PLATFORM STREQUAL "test")
  add_executable(test_wake_word tests/test_wake_word.c)
  target_link_libraries(test_wake_word PRIVATE wake_word)
  target_compile_definitions(core PRIVATE LOCK_S=1 APPLY_S=1 WAKE_QUIET_S=1 TRIAL_ALIVE_S=1 TRIAL_LIMIT_S=2 TRIAL_RETRY_S=1 SCENERY_EVERY_S=1 SCENERY_RETRY_S=1)
  foreach(t protocol mcp session update weather news storage quiet player countdown reminder todo briefing pin_grid lunar lang web web_action album scenery)
    add_executable(test_${t} tests/test_${t}.c)
    target_link_libraries(test_${t} PRIVATE core)
  endforeach()
  add_executable(test_device_tools tests/test_device_tools.c src/ui/talk/device_tools.c src/ui/talk/tool_panel.c src/ui/talk/tool_timer.c
                 src/ui/talk/tool_reminder.c src/ui/talk/tool_todo.c src/ui/talk/tool_music.c src/ui/talk/tool_day.c)
  target_include_directories(test_device_tools PRIVATE ${UI_DIRS})
  target_link_libraries(test_device_tools PRIVATE core)
  add_executable(test_fingers tests/test_fingers.c src/platform/fingers.c)
  target_include_directories(test_fingers PRIVATE src/platform)
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux")      # dùng pipe2, F_SETPIPE_SZ
    add_executable(test_pcm_board tests/test_pcm_board.c src/audio/pcm_board.c)
    target_compile_definitions(test_pcm_board PRIVATE APP_BOARD)
    target_link_libraries(test_pcm_board PRIVATE core)
    add_executable(test_wifi tests/test_wifi.c src/platform/wifi.c src/platform/wifi_board.c src/platform/wifi_events.c)
    target_compile_definitions(test_wifi PRIVATE APP_BOARD)
    target_link_libraries(test_wifi PRIVATE core)
  endif()
  return()
endif()

set(LVGL_DIR ${CMAKE_CURRENT_SOURCE_DIR}/third_party/lvgl)
file(GLOB_RECURSE LVGL_SRC ${LVGL_DIR}/src/*.c)
if(PLATFORM STREQUAL "board")
  enable_language(ASM)
  file(GLOB_RECURSE LVGL_ASM ${LVGL_DIR}/src/draw/sw/blend/neon/*.S)
  list(APPEND LVGL_SRC ${LVGL_ASM})
endif()
add_library(lvgl STATIC ${LVGL_SRC})
target_include_directories(lvgl PUBLIC ${LVGL_DIR} ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(lvgl PUBLIC LV_CONF_INCLUDE_SIMPLE LV_INV_BUF_SIZE=96)   # 96: mưa làm mới từng vạch, đừng vẽ lại cả màn
target_compile_options(lvgl PRIVATE -w)

# Nhúng font và ảnh nền thành mảng C
set(FONT_C ${CMAKE_CURRENT_BINARY_DIR}/font_data.c)
file(WRITE ${FONT_C} "#include <stddef.h>\n")
foreach(n RANGE 1 7)                       # bìa đĩa ở màn Khám phá và Danh sách
  list(APPEND COVERS "cover_${n}:assets/nen/bia-${n}.png" "cover_small_${n}:assets/nen/bia-nho-${n}.png")
endforeach()
foreach(pair "day:ngay" "wet:mua" "dusk:chieu" "night:dem")      # theme Ruộng bậc thang và Thành phố: bốn cảnh, mỗi cảnh ba màn
  string(REPLACE ":" ";" pair ${pair})
  list(GET pair 0 name)
  list(GET pair 1 file)
  list(APPEND TERRACE "terrace_${name}_pins:assets/nen/rbt-${file}-ghim.png" "terrace_${name}:assets/nen/rbt-${file}-chinh.png" "terrace_${name}_apps:assets/nen/rbt-${file}-ungdung.png")
  list(APPEND CITY "city_${name}_pins:assets/nen/tp-${file}-ghim.jpg" "city_${name}:assets/nen/tp-${file}-chinh.jpg" "city_${name}_apps:assets/nen/tp-${file}-ungdung.jpg")
endforeach()
foreach(pair "font_ttf:fonts/Montserrat-Medium.ttf" "icon_ttf:fonts/mdi-subset.ttf"
  "scene_dusk:assets/nen/chieu.png" "scene_day:assets/nen/ngay.png"
  "scene_night:assets/nen/dem.png" "scene_wet:assets/nen/ngay-mua.png"
  "setup_hello:assets/nen/tl-chao.png" "setup_wifi:assets/nen/tl-wifi.png"
  "setup_pass:assets/nen/tl-mat-khau.png" "setup_sail:assets/nen/tl-noi.png"
  "setup_server:assets/nen/tl-server.png" "setup_sail2:assets/nen/tl-noi-server.png"
  "setup_code:assets/nen/tl-ma.png" "boat:assets/nen/thuyen.png"
  "bell:assets/nen/nl-chuong.png" "hourglass:assets/nen/nl-dong-ho.png"
  "wave_back:assets/nen/nl-song1.png" "wave_front:assets/nen/nl-song2.png"
  "timer_boat:assets/nen/hg-thuyen.png"
  "house:assets/nen/rbt-nha.png" "stork:assets/nen/rbt-co.png" "car:assets/nen/tp-xe.png"
  "hill_left:assets/nen/doi1.png" "hill_right:assets/nen/doi2.png" ${COVERS} ${TERRACE} ${CITY})
  string(REPLACE ":" ";" pair ${pair})
  list(GET pair 0 name)
  list(GET pair 1 file)
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/${file})
  file(READ ${file} hex HEX)
  string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," bytes "${hex}")
  file(APPEND ${FONT_C} "const unsigned char ${name}_data[] = {${bytes}};\nconst size_t ${name}_size = sizeof(${name}_data);\n")
endforeach()

file(GLOB UI_SRC CONFIGURE_DEPENDS src/ui/*.c src/ui/*/*.c src/platform/*.c src/audio/pcm_*.c)
list(REMOVE_ITEM UI_SRC ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/storage.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/quiet.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/log.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/mono.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/utf8.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/lang.c ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/lang_en.c)   # đã ở trong core
add_executable(vela-panel ${UI_SRC} ${FONT_C})
target_include_directories(vela-panel PRIVATE ${UI_DIRS})
target_link_libraries(vela-panel PRIVATE core wake_word lvgl)
set_source_files_properties(${UI_SRC} PROPERTIES COMPILE_OPTIONS "${WARN}")

if(PLATFORM STREQUAL "sim")
  find_package(SDL2 REQUIRED)
  target_include_directories(lvgl PUBLIC ${SDL2_INCLUDE_DIRS} ${SDL2_INCLUDE_DIRS}/..)
  target_link_libraries(lvgl PUBLIC ${SDL2_LIBRARIES})
  add_compile_definitions(APP_SIM)
else()
  add_compile_definitions(APP_BOARD)
  target_link_libraries(vela-panel PRIVATE -static -Wl,-z,noexecstack)
endif()
