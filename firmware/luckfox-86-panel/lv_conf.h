/* Cấu hình LVGL v9.2 cho Luckfox Pico 86 Panel (720x720). Mục nào không ghi
 * ở đây sẽ lấy giá trị mặc định trong lvgl/src/lv_conf_internal.h. */
#ifndef LV_CONF_H
#define LV_CONF_H

#define LV_COLOR_DEPTH 32

/* Dùng malloc/memcpy/sprintf của libc thay cho bộ cấp phát nội bộ 64 KB */
#define LV_USE_STDLIB_MALLOC  LV_STDLIB_CLIB
#define LV_USE_STDLIB_STRING  LV_STDLIB_CLIB
#define LV_USE_STDLIB_SPRINTF LV_STDLIB_CLIB

#define LV_DEF_REFR_PERIOD 20
#define LV_USE_LOG 1
#define LV_LOG_LEVEL LV_LOG_LEVEL_WARN
#define LV_LOG_PRINTF 1

#define LV_FONT_MONTSERRAT_20 1
#define LV_FONT_MONTSERRAT_24 1
#define LV_FONT_MONTSERRAT_28 1
#define LV_FONT_MONTSERRAT_40 1
#define LV_FONT_MONTSERRAT_48 1   /* chỉ dùng cho ký hiệu trên nút điều khiển */
#define LV_FONT_DEFAULT &lv_font_montserrat_24

#define LV_USE_SNAPSHOT 1            /* chụp màn hình bản sim (VELA_SHOT) */

/* Font TTF nhúng (Montserrat đầy đủ, có tiếng Việt) render lúc chạy bằng stb_truetype */
#define LV_USE_TINY_TTF 1
#define LV_TINY_TTF_FILE_SUPPORT 0
#define LV_TINY_TTF_CACHE_GLYPH_CNT 512   /* chữ Việt có dấu nhiều glyph: tránh khung chậm khi cuộn */
#define LV_USE_LODEPNG 1             /* giải nén ảnh nền (scene.c) */
#define LV_USE_TJPGD 1               /* giải nén ảnh nền kiểu ảnh chụp (scene.c) */
#define LV_USE_QRCODE 1              /* địa chỉ trang web của panel (web_screen.c) */
#define LV_USE_DEMO_WIDGETS 0
#define LV_BUILD_EXAMPLES 0

#if defined(APP_SIM)
  #define LV_USE_SDL 1
  #define LV_SDL_INCLUDE_PATH <SDL2/SDL.h>
  #define LV_SDL_RENDER_MODE LV_DISPLAY_RENDER_MODE_DIRECT
  #define LV_SDL_BUF_COUNT 1
  #define LV_SDL_FULLSCREEN 0
  #define LV_SDL_DIRECT_EXIT 1
  #define LV_SDL_MOUSEWHEEL_MODE LV_SDL_MOUSEWHEEL_MODE_ENCODER
#else
  #define LV_USE_LINUX_FBDEV 1
  #define LV_LINUX_FBDEV_BSD 0
  #define LV_LINUX_FBDEV_RENDER_MODE LV_DISPLAY_RENDER_MODE_PARTIAL
  #define LV_LINUX_FBDEV_BUFFER_COUNT 0
  #define LV_LINUX_FBDEV_BUFFER_SIZE 60
  #define LV_USE_EVDEV 1
  /* Tô/trộn màu bằng lệnh NEON (src/draw/sw/blend/neon/lv_blend_neon.S); tắt bằng APP_NO_NEON */
  #ifndef APP_NO_NEON
    #define LV_USE_DRAW_SW_ASM LV_DRAW_SW_ASM_NEON
  #endif
#endif

#endif
