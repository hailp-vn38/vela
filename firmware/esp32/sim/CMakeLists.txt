cmake_minimum_required(VERSION 3.16)
project(vela_ui_sim C CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_C_STANDARD 11)

set(FW ${CMAKE_CURRENT_SOURCE_DIR}/..)
set(LVGL_DIR ${FW}/managed_components/lvgl__lvgl)
set(FONTS_DIR ${FW}/managed_components/78__xiaozhi-fonts)
set(SIM_FONT_SIZE 20_4 CACHE STRING "Font size suffix (matches main/CMakeLists.txt BUILTIN_*_FONT)")
set(SIM_WIDTH 240 CACHE STRING "")
set(SIM_HEIGHT 320 CACHE STRING "")

find_package(SDL2 REQUIRED)

file(GLOB_RECURSE LVGL_SRC ${LVGL_DIR}/src/*.c)
list(FILTER LVGL_SRC EXCLUDE REGEX "/src/drivers/(wayland|x11|nuttx|evdev|libinput|opengles|qnx|uefi|windows|display|draw)/")
list(FILTER LVGL_SRC EXCLUDE REGEX "lv_sdl_egl\\.c")
list(FILTER LVGL_SRC EXCLUDE REGEX "/src/(libs/(freetype|ffmpeg|rlottie|thorvg|gstreamer|barcode|qrcode|tiny_ttf|gltf|nanovg)|draw/(vg_lite|nema_gfx|dma2d|eve|opengles|nxp|renesas|sdl|espressif|arm2d|wgpu|ppa)|stdlib/(micropython|rtthread|uefi))/")
list(FILTER LVGL_SRC EXCLUDE REGEX "/src/draw/sw/blend/(neon|helium|riscv_v)/")
list(FILTER LVGL_SRC EXCLUDE REGEX "(helium|neon|_asm|_arm|riscv)")

file(GLOB FONT_SRC ${FONTS_DIR}/src/*.c)

set(MAIN ${FW}/main)
set(UI_SRC
    ${MAIN}/display/lcd_display.cc
    ${MAIN}/display/display.cc
    ${MAIN}/display/text_glyph.cc
    ${MAIN}/display/lvgl_display/lvgl_display.cc
    ${MAIN}/display/lvgl_display/lvgl_theme.cc
    ${MAIN}/display/lvgl_display/lvgl_font.cc
    ${MAIN}/display/lvgl_display/lvgl_image.cc
    ${MAIN}/display/lvgl_display/emoji_collection.cc
    ${MAIN}/display/lvgl_display/dynamic_glyph_cache.cc
    ${MAIN}/display/lvgl_display/gif/lvgl_gif.cc
    ${MAIN}/display/lvgl_display/gif/gifdec.c)

add_executable(vela_ui_sim sim_main.cc sim_stubs.cc ${UI_SRC} ${LVGL_SRC} ${FONT_SRC})
target_compile_definitions(vela_ui_sim PRIVATE
    LV_CONF_INCLUDE_SIMPLE LV_LVGL_H_INCLUDE_SIMPLE
    BUILTIN_TEXT_FONT=font_noto_sans_basic_${SIM_FONT_SIZE}
    BUILTIN_ICON_FONT=font_material_symbols_${SIM_FONT_SIZE}
    SIM_WIDTH=${SIM_WIDTH} SIM_HEIGHT=${SIM_HEIGHT})
# shim first so quote/angle includes of ESP-IDF headers resolve to the stubs
target_include_directories(vela_ui_sim BEFORE PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/shim ${CMAKE_CURRENT_SOURCE_DIR})
target_include_directories(vela_ui_sim PRIVATE
    ${LVGL_DIR} ${LVGL_DIR}/src ${FONTS_DIR}/include
    ${MAIN} ${MAIN}/display ${MAIN}/display/lvgl_display ${MAIN}/display/lvgl_display/gif ${MAIN}/display/lvgl_display/jpg)
target_link_libraries(vela_ui_sim PRIVATE SDL2::SDL2 pthread m)
target_compile_options(vela_ui_sim PRIVATE -w)
# lv_conf.h includes <SDL2/SDL.h>, so expose the parent of the SDL2 include dir
get_target_property(_sdl_inc SDL2::SDL2 INTERFACE_INCLUDE_DIRECTORIES)
foreach(d ${_sdl_inc})
    target_include_directories(vela_ui_sim PRIVATE ${d} ${d}/..)
endforeach()
