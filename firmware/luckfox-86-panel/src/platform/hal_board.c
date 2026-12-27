#ifdef APP_BOARD
/* Luckfox Pico 86 Panel: DRM (vsync) hoặc fbdev, cảm ứng GT911 ở /dev/input/event0 */
#include "drm_disp.h"
#include "hal.h"
#include "lvgl.h"
#include <fcntl.h>
#include <linux/input.h>
#include <time.h>
#include <unistd.h>

#define TOUCH "/dev/input/event0"

static int touch_fd = -1;                     /* mở riêng để đọc đủ các ngón; lv_evdev vẫn đọc 1 ngón như cũ */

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
    if (!lv_evdev_create(LV_INDEV_TYPE_POINTER, TOUCH)) LV_LOG_WARN("không mở được " TOUCH);
    touch_fd = open(TOUCH, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
}

void hal_fingers(fingers_t *f)
{
    struct input_event e;
    while (touch_fd >= 0 && read(touch_fd, &e, sizeof(e)) == (ssize_t)sizeof(e)) fingers_feed(f, e.type, e.code, e.value);
}

void hal_debug_init(void (*on_key)(char key)) { (void)on_key; }
#endif
