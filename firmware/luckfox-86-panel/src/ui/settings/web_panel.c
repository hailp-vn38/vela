#include "web_panel.h"
#include "album.h"
#include "backlight.h"
#include "cJSON.h"
#include "chime.h"
#include "countdown.h"
#include "device.h"
#include "forecast.h"
#include "home_data.h"
#include "lang.h"
#include "music_data.h"
#include "photo_frame.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "speaker.h"
#include "sysinfo.h"
#include "update.h"
#include "voice.h"
#include "web.h"
#include "wifi.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

extern const unsigned char font_ttf_data[], icon_ttf_data[];
extern const size_t font_ttf_size, icon_ttf_size;

bool panel_ip(char *out, size_t cap)
{
    wifi_status_t st;
    wifi_get(NULL, 0, &st, NULL, NULL, 0);
    snprintf(out, cap, "%s", st.connected ? st.ip : "");
    return out[0] || sysinfo_ip("eth0", out, (int)cap);
}

bool web_address(char *out, size_t cap)
{
    char ip[20];
    int port = web_port();
    out[0] = 0;
    if (!port || !panel_ip(ip, sizeof(ip))) return false;
    snprintf(out, cap, port == 80 ? "http://%s" : "http://%s:%d", ip, port);
    return true;
}

static void add_network(cJSON *o)
{
    char text[SERVER_MAX];
    int dbm;
    static const char *const LINK[] = { [LINK_NONE] = "unknown", [LINK_CHECKING] = "checking", [LINK_CODE] = "code", [LINK_OK] = "ok",
                                        [LINK_FAIL] = "refused", [LINK_UNREACHABLE] = "unreachable" };
    if (wifi_link(text, WIFI_SSID_MAX, &dbm)) {
        cJSON *w = cJSON_AddObjectToObject(o, "wifi");
        cJSON_AddStringToObject(w, "ssid", text);
        cJSON_AddNumberToObject(w, "dbm", dbm);
    }
    if (panel_ip(text, 20)) cJSON_AddStringToObject(o, "ip", text);
    cJSON *s = cJSON_AddObjectToObject(o, "server");
    server_address(text, sizeof(text));
    cJSON_AddStringToObject(s, "address", text);
    cJSON_AddStringToObject(s, "link", LINK[voice_link(NULL, 0)]);
}

static void add_device(cJSON *o)
{
    static const char *const UPDATE[] = { [UPDATE_OFF] = "off", [UPDATE_NONE] = "none", [UPDATE_CHECKING] = "checking", [UPDATE_DOWNLOADING] = "downloading",
                                          [UPDATE_READY] = "ready", [UPDATE_UNREACHABLE] = "unreachable", [UPDATE_FAILED] = "failed" };
    int total, left = sysinfo_disk_mb(&total);
    cJSON_AddStringToObject(o, "version", FIRMWARE_VERSION);
    cJSON_AddStringToObject(o, "device_id", device_id());
    cJSON_AddStringToObject(o, "update", UPDATE[update_state(NULL)]);
    cJSON_AddNumberToObject(o, "uptime", sysinfo_uptime());
    cJSON_AddNumberToObject(o, "memory_mb", sysinfo_free_mb());
    cJSON_AddNumberToObject(o, "disk_mb", left);
    cJSON_AddNumberToObject(o, "disk_total_mb", total);
}

static void add_activity(cJSON *o)
{
    const music_t *m = music_now();
    if (m->on) {
        cJSON *t = cJSON_AddObjectToObject(o, "music");
        cJSON_AddStringToObject(t, "title", m->title);
        cJSON_AddStringToObject(t, "artist", m->artist);
        cJSON_AddBoolToObject(t, "paused", m->paused);
    }
    cJSON *timers = cJSON_AddArrayToObject(o, "timers");
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        cJSON *t = cJSON_CreateObject();
        cJSON_AddStringToObject(t, "name", countdown[i].text);
        cJSON_AddNumberToObject(t, "left", countdown_left(i));
        cJSON_AddNumberToObject(t, "total", countdown[i].total);
        cJSON_AddBoolToObject(t, "paused", countdown[i].held != 0);
        cJSON_AddItemToArray(timers, t);
    }
    const reminder_t *r = reminder_next();
    if (r) {
        char when[24];
        reminder_when(r->at, time(NULL), when, sizeof(when));
        cJSON *t = cJSON_AddObjectToObject(o, "reminder");
        cJSON_AddStringToObject(t, "text", r->text);
        cJSON_AddStringToObject(t, "when", when);
    }
    char place[64];
    if (home_data.weather.on && forecast_place(place, sizeof(place))) {
        cJSON *t = cJSON_AddObjectToObject(o, "weather");
        cJSON_AddStringToObject(t, "place", place);
        cJSON_AddStringToObject(t, "text", home_data.weather.text);
        cJSON_AddNumberToObject(t, "temp", home_data.weather.temp);
    }
}

static void publish(void)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "lang", lang_get() == LANG_EN ? "en" : "vi");
    add_network(o);
    add_device(o);
    add_activity(o);
    cJSON_AddNumberToObject(o, "album", album_version());
    cJSON_AddNumberToObject(o, "volume", speaker_volume());
    cJSON_AddNumberToObject(o, "brightness", backlight_get());
    cJSON_AddNumberToObject(o, "idle", screensaver_idle());
    cJSON_AddNumberToObject(o, "saver_day", screensaver_light(false));
    cJSON_AddNumberToObject(o, "saver_night", screensaver_light(true));
    cJSON_AddBoolToObject(o, "wake_word", voice_wake_enabled());
    cJSON_AddBoolToObject(o, "chime", chime_enabled());
    cJSON_AddBoolToObject(o, "quiet_nightly", quiet_nightly());
    cJSON_AddBoolToObject(o, "saver_photos", photo_frame_enabled());
    cJSON_AddBoolToObject(o, "quiet", quiet_on());
    web_publish(cJSON_PrintUnformatted(o));
    cJSON_Delete(o);
}

static void apply(const web_change_t *c)
{
    if (c->volume != WEB_KEEP) speaker_set_volume(c->volume, true);
    if (c->brightness != WEB_KEEP) backlight_set(c->brightness, true);
    if (c->idle != WEB_KEEP) screensaver_set_idle(c->idle);
    if (c->saver_day != WEB_KEEP) screensaver_set_light(false, c->saver_day, true);
    if (c->saver_night != WEB_KEEP) screensaver_set_light(true, c->saver_night, true);
    if (c->wake_word != WEB_KEEP) voice_set_wake(c->wake_word);
    if (c->chime != WEB_KEEP) chime_set(c->chime);
    if (c->quiet_nightly != WEB_KEEP) quiet_set_nightly(c->quiet_nightly);
    if (c->saver_photos != WEB_KEEP) photo_frame_set(c->saver_photos);
    screensaver_relight();
    if (c->english == WEB_KEEP || c->english == (lang_get() == LANG_EN)) return;
    lang_set(c->english ? LANG_EN : LANG_VI);
    screen_reload();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    static uint32_t last;
    web_change_t c;
    bool changed = web_take(&c);
    if (changed) apply(&c);
    if (!changed && (web_state() != WEB_ON || lv_tick_elaps(last) < 1000)) return;
    last = lv_tick_get();
    publish();
}

void web_panel_init(void)
{
    web_add_file("/font.ttf", "font/ttf", font_ttf_data, font_ttf_size);        /* cùng chữ và biểu tượng với màn hình */
    web_add_file("/icons.ttf", "font/ttf", icon_ttf_data, icon_ttf_size);
    web_start();
    lv_timer_create(tick, 50, NULL);
}
