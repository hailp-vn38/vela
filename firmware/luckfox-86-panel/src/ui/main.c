#include "album.h"
#include "backlight.h"
#include "demo.h"
#include "device_tools.h"
#include "fonts.h"
#include "forecast.h"
#include "gestures.h"
#include "hal.h"
#include "music_data.h"
#include "news_parts.h"
#include "photo_frame.h"
#include "quiet.h"
#include "reminder.h"
#include "scenery.h"
#include "screens.h"
#include "setup.h"
#include "sysinfo.h"
#include "todo.h"
#include "updater.h"
#include "voice.h"
#include "web_panel.h"
#include "wifi.h"
#include <stdlib.h>
#include <unistd.h>

int main(void)
{
    sysinfo_init();
    lv_init();
    hal_init();
    fonts_init();
    quiet_init();
    wifi_start();
    device_panel_init();
    voice_start();
    weather_start();
    screens_init();
    screensaver_init();
    gestures_init();
    backlight_init();
    forecast_init();
    news_parts_init();
    if (!getenv("VELA_DEMO")) { reminder_load(); todo_load(); }        /* demo có dữ liệu mẫu, không đụng tới dữ liệu thật */
    music_init();
    demo_init(getenv("VELA_DEMO"));
    if (!getenv("VELA_DEMO")) { news_start(); updater_init(); }
    album_init();
    scenery_init();
    photo_frame_init();
    web_panel_init();
    hal_debug_init(demo_key);

    const char *open = getenv("VELA_OPEN");           /* mở thẳng một màn để thử, tên ở device_panel.c */
    if (open) panel_open(open);
    else if (!getenv("VELA_DEMO") && setup_needed()) screen_open(&screen_hello);

    for (;;) {
        uint32_t ms = lv_timer_handler();
        if (ms < 2) ms = 2;                           /* không quay rỗng chiếm CPU */
        if (ms > 10) ms = 10;                         /* cảm ứng vẫn nhạy */
        usleep(ms * 1000);
    }
}
