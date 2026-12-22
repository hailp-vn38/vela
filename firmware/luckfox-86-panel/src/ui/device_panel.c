/* Nối tool của trợ lý với giao diện: lấy lệnh từ luồng phiên, chạy trên luồng LVGL */
#include "alert.h"
#include "answer.h"
#include "device_tools.h"
#include "forecast.h"
#include "home.h"
#include "screens.h"
#include "voice.h"
#include <stdlib.h>
#include <string.h>

#define SETTLE_MS 500                         /* chờ lớp thoại dọn xong: nó tắt màn chờ khi phiên kết thúc */

static bool sleep_wanted;
static uint32_t busy_at;

static const struct { const char *name; const screen_t *screen; } SCREEN[] = {
    { "weather", &screen_weather }, { "timer", &screen_timer }, { "calendar", &screen_calendar }, { "settings", &screen_settings },
    { "music", &screen_music }, { "home", &screen_home } };
#define SCREENS (sizeof(SCREEN) / sizeof(*SCREEN))

void panel_open(const char *name)
{
    if (!strcmp(name, "home")) home_show(PAGE_HOME);
    else if (!strcmp(name, "apps")) home_show(PAGE_APPS);
    else if (!strcmp(name, "pins")) home_show(PAGE_PINS);
    else if (!strcmp(name, "weather")) weather_open();
    else for (size_t i = 0; i < SCREENS; i++) if (!strcmp(name, SCREEN[i].name)) screen_open(SCREEN[i].screen);
}

const char *panel_screen(void)
{
    for (size_t i = 0; i < SCREENS; i++) if (screen_is(SCREEN[i].screen)) return SCREEN[i].name;
    return "other";
}

void panel_sleep(void) { sleep_wanted = true; }

const wx_t *panel_weather(int *hour, int *age_s)
{
    *age_s = forecast_age();
    return forecast_get(hour);
}

bool panel_place(char *name, size_t cap) { return forecast_place(name, cap); }

void panel_show_forecast(const char *day, const char *text, int temp, wx_kind_t kind)
{
    lv_strlcpy(home_data.forecast.day, day, sizeof(home_data.forecast.day));
    lv_strlcpy(home_data.forecast.text, text, sizeof(home_data.forecast.text));
    home_data.forecast.temp = temp;
    home_data.forecast.sky = kind >= WX_DRIZZLE ? SKY_RAIN : kind >= WX_CLOUDY ? SKY_CLOUDY : SKY_CLEAR;
    answer_forecast();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    voice_tool_t call;
    if (voice_tool_next(&call)) {
        bool error;
        char *text = device_tools_run(call.name, call.args, &error);
        voice_tool_done(&call, text, error);
        free(text);
        free(call.args);
    }
    if (voice_get(NULL, 0) != VOICE_IDLE) busy_at = lv_tick_get();
    else if (sleep_wanted && lv_tick_elaps(busy_at) >= SETTLE_MS) {
        sleep_wanted = false;
        if (!alert_active()) screensaver_show();
    }
}

void device_panel_init(void)
{
    voice_set_tools(device_tools_list());
    lv_timer_create(tick, 20, NULL);
}
