#ifdef APP_BOARD
/* Luckfox Pico 86 Panel: DRM (vsync) hoặc fbdev, cảm ứng GT911 ở /dev/input/event0 */
#include "drm_disp.h"
#include "hal.h"
#include "lvgl.h"
#include <time.h>

static uint32_t tick_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint32_t)(ts.tv_sec * 1000u + ts.tv_nsec / 1000000u);
}

void hal_init(void)
{
    lv_tick_set_cb(tick_ms);
    lv_display_t *d = drm_disp_create("/dev/dri/card0");
    if (!d) {
        d = lv_linux_fbdev_create();
        lv_linux_fbdev_set_file(d, "/dev/fb0");
    }
    if (!lv_evdev_create(LV_INDEV_TYPE_POINTER, "/dev/input/event0")) LV_LOG_WARN("không mở được /dev/input/event0");
}

void hal_debug_init(void) {}
#endif
