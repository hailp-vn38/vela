#include "web_panel.h"
#include "album.h"
#include "backlight.h"
#include "cJSON.h"
#include "chime.h"
#include "countdown.h"
#include "device.h"
#include "fonts.h"
#include "forecast.h"
#include "home_data.h"
#include "lang.h"
#include "music_data.h"
#include "photo_frame.h"
#include "player.h"
#include "quiet.h"
#include "reminder.h"
#include "scene.h"
#include "scenery.h"
#include "slogan.h"
#include "screens.h"
#include "speaker.h"
#include "sysinfo.h"
#include "todo.h"
#include "update.h"
#include "voice.h"
#include "web.h"
#include "web_action.h"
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
        cJSON_AddNumberToObject(t, "at", m->at);
        cJSON_AddNumberToObject(t, "length", m->length);
    }
    cJSON *timers = cJSON_AddArrayToObject(o, "timers");
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", countdown[i].id);
        cJSON_AddStringToObject(t, "name", countdown[i].text);
        cJSON_AddNumberToObject(t, "left", countdown_left(i));
        cJSON_AddNumberToObject(t, "total", countdown[i].total);
        cJSON_AddBoolToObject(t, "paused", countdown[i].held != 0);
        cJSON_AddItemToArray(timers, t);
    }
    cJSON *reminders = cJSON_AddArrayToObject(o, "reminders");
    time_t now = time(NULL);
    for (int i = 0; i < reminder_count; i++) {
        const reminder_t *r = &reminder[i];
        char s[32];
        if (r->gone) continue;
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", r->id);
        cJSON_AddStringToObject(t, "text", r->text);
        reminder_clock(r->at, s, sizeof(s));
        cJSON_AddStringToObject(t, "time", s);
        reminder_day(r->at, now, s, sizeof(s));
        cJSON_AddStringToObject(t, "day", s);
        reminder_repeat(r->days, s, sizeof(s));
        cJSON_AddStringToObject(t, "repeat", s);
        cJSON_AddBoolToObject(t, "wake", r->wake);
        cJSON_AddItemToArray(reminders, t);
    }
    todo_tidy();
    cJSON *todos = cJSON_AddArrayToObject(o, "todos");       /* việc chưa xong rồi tới việc đã xong hôm nay */
    for (int i = 0; i < todo_count; i++) {
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", todo[i].id);
        cJSON_AddStringToObject(t, "text", todo[i].text);
        cJSON_AddBoolToObject(t, "done", i >= todo_open || todo[i].ticked);
        cJSON_AddItemToArray(todos, t);
    }
    char place[64];
    if (!forecast_place(place, sizeof(place))) return;
    cJSON_AddStringToObject(o, "place", place);
    if (home_data.weather.on) {
        cJSON *t = cJSON_AddObjectToObject(o, "weather");
        cJSON_AddStringToObject(t, "text", home_data.weather.text);
        cJSON_AddNumberToObject(t, "temp", home_data.weather.temp);
    }
}

/* ---- cài đặt: một cặp hàm cho mỗi dòng của web_settings.h ---- */

static int hours[2];                          /* giờ không làm phiền phải đổi cả cặp: xem apply() */
static bool reload;                           /* đổi xong thì màn đang mở phải dựng lại */

static int get_volume(void) { return speaker_volume(); }
static void set_volume(int v) { speaker_set_volume(v, true); }
static int get_brightness(void) { return backlight_get(); }
static void set_brightness(int v) { backlight_set(v, true); }
static int get_idle(void) { return screensaver_idle(); }
static void set_idle(int v) { screensaver_set_idle(v); }
static int get_saver_day(void) { return screensaver_light(false); }
static void set_saver_day(int v) { screensaver_set_light(false, v, true); }
static int get_saver_night(void) { return screensaver_light(true); }
static void set_saver_night(int v) { screensaver_set_light(true, v, true); }
static int get_saver_photos(void) { return photo_frame_source(); }
static void set_saver_photos(int v) { photo_frame_set((photos_t)v); }
static int get_saver_every(void) { return photo_frame_every(); }
static void set_saver_every(int v) { photo_frame_set_every(v); }
static int get_wake_word(void) { return voice_wake_enabled(); }
static void set_wake_word(int v) { voice_set_wake(v); }
static int get_chime(void) { return chime_enabled(); }
static void set_chime(int v) { chime_set(v); }
static int get_quiet_nightly(void) { return quiet_nightly(); }
static void set_quiet_nightly(int v) { quiet_set_nightly(v); }
static int get_quiet_from(void) { int from, to; quiet_hours(&from, &to); return from; }
static void set_quiet_from(int v) { hours[0] = v; }
static int get_quiet_to(void) { int from, to; quiet_hours(&from, &to); return to; }
static void set_quiet_to(int v) { hours[1] = v; }
static int get_english(void) { return lang_get() == LANG_EN; }
static void set_english(int v) { if (v != get_english()) { lang_set(v ? LANG_EN : LANG_VI); reload = true; } }
static int get_text_size(void) { return text_size(); }
static void set_text_size(int v) { if (v != get_text_size()) { text_size_set((text_size_t)v); reload = true; } }
static int get_theme(void) { return theme_get(); }
static void set_theme(int v) { if (v != get_theme()) { theme_set((theme_t)v); reload = true; } }

static void add_settings(cJSON *o)
{
#define ADD(name, min, max, kind) if (kind == WEB_SWITCH) cJSON_AddBoolToObject(o, #name, get_##name()); else cJSON_AddNumberToObject(o, #name, get_##name());
    WEB_SETTINGS(ADD)
#undef ADD
}

static void apply(const web_change_t *c)
{
    quiet_hours(&hours[0], &hours[1]);
    reload = false;
#define SET(name, min, max, kind) if (c->name != WEB_KEEP) set_##name(c->name);
    WEB_SETTINGS(SET)
#undef SET
    quiet_set_hours(hours[0], hours[1]);
    screensaver_relight();
    if (reload) screen_reload();
}

static void publish(void)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "lang", get_english() ? "en" : "vi");
    add_network(o);
    add_device(o);
    add_activity(o);
    cJSON_AddNumberToObject(o, "album", album_version());
    add_settings(o);
    cJSON_AddStringToObject(o, "slogan", slogan_get());
    scenery_t pictures = scenery_get();
    cJSON *s = cJSON_AddObjectToObject(o, "scenery");
    cJSON_AddNumberToObject(s, "count", pictures.count);
    cJSON_AddNumberToObject(s, "left", pictures.left);
    cJSON_AddBoolToObject(s, "failed", pictures.failed);
    cJSON_AddBoolToObject(o, "quiet", quiet_on());
    web_publish(cJSON_PrintUnformatted(o));
    cJSON_Delete(o);
}

/* id: một bài trong kết quả tìm gần nhất của trang web */
static const char *open_song(const char *id)
{
    track_t found[PLAYER_FOUND];
    int n = player_found(FIND_WEB, found);
    if (!id) return "bad_request";
    for (int i = 0; i < n; i++) {
        if (strcmp(found[i].id, id)) continue;
        player_play(&found[i]);
        music_sync();
        return NULL;
    }
    return "gone";
}

/* Nhạc đi qua music_data.h nên không nằm trong web_action.c */
static const char *music_action(const char *name, const cJSON *o)
{
    const music_t *m = music_now();
    const cJSON *at = cJSON_GetObjectItemCaseSensitive(o, "at");
    bool play = !strcmp(name, "music_play"), seek = !strcmp(name, "music_seek");
    if (!strcmp(name, "music_open")) return open_song(cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "id")));
    if (seek && (!cJSON_IsNumber(at) || at->valueint < 0)) return "bad_request";
    if (!m->on) return "gone";
    if (play || !strcmp(name, "music_pause")) { if (m->paused == play) music_command(MUSIC_PAUSE, 0); }
    else if (!strcmp(name, "music_next")) music_command(MUSIC_NEXT, 0);
    else if (!strcmp(name, "music_previous")) music_command(MUSIC_PREV, 0);
    else if (seek) music_command(MUSIC_SEEK, LV_MIN(at->valueint, m->length));
    else return "bad_request";
    return NULL;
}

static bool act(void)
{
    cJSON *o = web_take_action();
    if (!o) return false;
    const char *name = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "action"));
    web_action_result(name && !strncmp(name, "music_", 6) ? music_action(name, o) : web_action(o));
    cJSON_Delete(o);
    return true;
}

static void tick(lv_timer_t *t)
{
    (void)t;
    static uint32_t last;
    web_change_t c;
    bool changed = web_take(&c);
    if (changed) apply(&c);
    else changed = act();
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
