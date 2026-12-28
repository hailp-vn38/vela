/* Nối tool của trợ lý với giao diện: lấy lệnh từ luồng phiên, chạy trên luồng LVGL */
#include "alert.h"
#include "answer.h"
#include "device_tools.h"
#include "forecast.h"
#include "home.h"
#include "music_data.h"
#include "screens.h"
#include "voice.h"
#include <stdlib.h>
#include <string.h>

#define SETTLE_MS 500                         /* chờ lớp thoại dọn xong: nó tắt màn chờ khi phiên kết thúc */

static bool sleep_wanted;
static uint32_t busy_at;

static void open_home(void) { home_show(PAGE_HOME); }
static void open_apps(void) { home_show(PAGE_APPS); }
static void open_pins(void) { home_show(PAGE_PINS); }
static void open_place(void) { place_open(NULL); }

/* Mọi màn mở được bằng tên: tool của trợ lý và VELA_OPEN. open = NULL: mở thẳng screen */
static const struct { const char *name; const screen_t *screen; void (*open)(void); } SCREEN[] = {
    { "home", &screen_home, open_home }, { "apps", NULL, open_apps }, { "pins", NULL, open_pins },
    { "weather", &screen_weather, weather_open }, { "place", &screen_place, open_place },
    { "timer", &screen_timer, NULL }, { "calendar", &screen_calendar, NULL }, { "reminder", &screen_reminder, NULL }, { "todo", &screen_todo, NULL },
    { "music", &screen_music, music_open }, { "music-search", &screen_music_search, NULL }, { "music-explore", &screen_explore, NULL }, { "music-lyrics", &screen_lyrics, NULL }, { "speaker", &screen_speaker, NULL }, { "settings", &screen_system, system_open }, { "system", &screen_system, system_open }, { "wifi", &screen_wifi, NULL }, { "web", &screen_web, NULL },
    { "briefing", &screen_briefing, briefing_open }, { "news", &screen_news, NULL }, { "album", &screen_album, NULL }, { "server", &screen_server, NULL }, { "pick", &screen_pick, NULL }, { "setup", &screen_hello, NULL } };
#define SCREENS (sizeof(SCREEN) / sizeof(*SCREEN))

bool panel_open(const char *name)
{
    for (size_t i = 0; i < SCREENS; i++) {
        if (strcmp(name, SCREEN[i].name)) continue;
        if (SCREEN[i].open) SCREEN[i].open();
        else screen_open(SCREEN[i].screen);
        return true;
    }
    return false;
}

const char *panel_screen(void)
{
    for (size_t i = 0; i < SCREENS; i++) if (SCREEN[i].screen && screen_is(SCREEN[i].screen)) return SCREEN[i].name;
    return "other";
}

void panel_music(void)
{
    music_sync();
    screen_open(&screen_music);
}

void panel_music_found(void) { music_search_show(); }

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
    home_data.forecast.sky = forecast_sky(kind);
    answer_forecast();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    static voice_tool_t call;
    static bool running;
    bool error;
    char *text = running ? device_tools_poll(&error) : NULL;
    if (!running && voice_tool_next(&call)) {
        running = true;
        text = device_tools_run(call.name, call.args, &error);
    }
    if (text) {
        running = false;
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
