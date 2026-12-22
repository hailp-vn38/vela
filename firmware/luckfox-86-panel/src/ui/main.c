#include "backlight.h"
#include "fonts.h"
#include "hal.h"
#include "screens.h"
#include "sysinfo.h"
#include "voice.h"
#include "wifi.h"
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(void)
{
    sysinfo_init();
    lv_init();
    hal_init();
    fonts_init();
    wifi_start();
    voice_start();
    screens_init();
    screensaver_init();
    backlight_init();
    hal_debug_init();

    const char *open = getenv("VELA_OPEN");           /* mở thẳng một màn để thử: settings, wifi, server */
    if (open && !strcmp(open, "settings")) screen_open(&screen_settings);
    if (open && !strcmp(open, "wifi")) screen_open(&screen_wifi);
    if (open && !strcmp(open, "server")) screen_open(&screen_server);

    for (;;) {
        uint32_t ms = lv_timer_handler();
        if (ms < 2) ms = 2;                           /* không quay rỗng chiếm CPU */
        if (ms > 10) ms = 10;                         /* cảm ứng vẫn nhạy */
        usleep(ms * 1000);
    }
}
