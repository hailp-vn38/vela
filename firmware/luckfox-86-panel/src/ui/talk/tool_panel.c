/* Tool của chính panel: âm lượng, độ sáng, mở màn, từ đánh thức, không làm phiền, trạng thái */
#include "tool.h"
#include "alert.h"
#include "answer.h"
#include "backlight.h"
#include "countdown.h"
#include "device_tools.h"
#include "player.h"
#include "quiet.h"
#include "reminder.h"
#include "speaker.h"
#include "utf8.h"
#include "voice.h"
#include "wifi.h"
#include <stdio.h>
#include <string.h>

static int clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

/* Mức mới từ `key` (đặt thẳng) hoặc delta (thêm bớt so với now, chạm biên thì dừng). Câu báo lỗi, hoặc NULL */
static char *level_arg(const cJSON *args, const char *key, int min, int now, int *to)
{
    int delta = 0;
    arg_t exact = int_arg(args, key, min, 100, to), change = int_arg(args, "delta", -100, 100, &delta);
    if (exact == ARG_BAD) return tool_fail("%s phải là số nguyên từ %d đến 100.", key, min);
    if (change == ARG_BAD) return tool_fail("delta phải là số nguyên từ -100 đến 100.");
    if (exact == change) return tool_fail("Cần đúng một trong hai: %s hoặc delta.", key);
    if (change == ARG_OK) *to = clamp(now + delta, min, 100);
    return NULL;
}

static char *set_volume(const cJSON *args)
{
    int from = speaker_volume(), to = 0;
    char pct[8], *err = level_arg(args, "volume", 0, from, &to);
    if (err) return err;
    speaker_set_volume(to, true);
    snprintf(pct, sizeof(pct), "%d%%", to);
    answer_level(pct, "Âm lượng", 0x2468a6, from, to);
    return tool_say("Âm lượng %d%%.", to);
}

static char *set_brightness(const cJSON *args)
{
    int from = backlight_get(), to = 0;
    char pct[8], *err = level_arg(args, "brightness", BACKLIGHT_MIN, from, &to);
    if (err) return err;
    backlight_set(to, true);
    snprintf(pct, sizeof(pct), "%d%%", to);
    answer_level(pct, "Độ sáng", 0x9a6414, from, to);
    return tool_say("Độ sáng %d%%.", to);
}

/* Các màn trợ lý được mở; id có trong bảng của device_panel.c */
static const struct { const char *id, *name; } SCREEN[] = {
    { "home", "màn chính" }, { "apps", "màn ứng dụng" }, { "pins", "màn ghim" }, { "weather", "màn thời tiết" }, { "timer", "màn hẹn giờ" },
    { "calendar", "màn lịch" }, { "reminder", "màn lời nhắc" }, { "todo", "màn việc cần làm" }, { "music", "màn nhạc" }, { "news", "màn tin tức" }, { "settings", "màn cài đặt" } };
#define SCREENS (sizeof(SCREEN) / sizeof(*SCREEN))

static void add_screens(cJSON *schema)
{
    cJSON *list = cJSON_AddArrayToObject(cJSON_GetObjectItem(cJSON_GetObjectItem(schema, "properties"), "screen"), "enum");
    for (size_t i = 0; i < SCREENS; i++) cJSON_AddItemToArray(list, cJSON_CreateString(SCREEN[i].id));
}

static char *open_screen(const cJSON *args)
{
    const char *id = str_arg(args, "screen");
    char list[128] = "";
    for (size_t i = 0; i < SCREENS; i++) {
        utf8_append(list, sizeof(list), i ? ", " : "");
        utf8_append(list, sizeof(list), SCREEN[i].id);
        if (!id || strcmp(id, SCREEN[i].id)) continue;
        panel_open(id);
        return tool_say("Đã mở %s.", SCREEN[i].name);
    }
    return tool_fail("screen phải là một trong: %s.", list);
}

static char *sleep_screen(const cJSON *args)
{
    (void)args;
    panel_sleep();
    return tool_say("Màn hình sẽ nghỉ khi cuộc trò chuyện kết thúc.");
}

static char *set_wake_word(const cJSON *args)
{
    bool on = false;
    if (bool_arg(args, "enabled", &on) != ARG_OK) return tool_fail("enabled phải là true hoặc false.");
    voice_set_wake(on);
    return tool_say(on ? "Đã bật từ đánh thức." : "Đã tắt từ đánh thức. Muốn gọi thì chạm nút micro trên màn hình.");
}

static char *set_quiet(const cJSON *args)
{
    bool on = false;
    int minutes = 0;
    time_t now = time(NULL);
    if (bool_arg(args, "enabled", &on) != ARG_OK) return tool_fail("enabled phải là true hoặc false.");
    if (int_arg(args, "minutes", 1, 1440, &minutes) == ARG_BAD) return tool_fail("minutes phải là số nguyên từ 1 đến 1440.");
    if (!quiet_set(on, minutes, now)) return tool_fail("Panel chưa có giờ đúng, cần nối mạng để lấy giờ.");
    if (!on) return tool_say("Đã tắt không làm phiền.");
    char at[8];
    reminder_clock(quiet_end(now), at, sizeof(at));
    return tool_say("Đã bật không làm phiền đến %s. Lời nhắc sẽ không kêu; báo thức và hẹn giờ vẫn reo.", at);
}

static char *get_status(const cJSON *args)
{
    (void)args;
    int dbm = 0;
    cJSON *o = cJSON_CreateObject();
    cJSON_AddNumberToObject(o, "volume", speaker_volume());
    cJSON_AddNumberToObject(o, "brightness", backlight_get());
    cJSON_AddBoolToObject(o, "wake_word", voice_wake_enabled());
    cJSON_AddBoolToObject(o, "do_not_disturb", quiet_on());
    cJSON *wifi = cJSON_AddObjectToObject(o, "wifi");         /* không trả tên mạng: kết quả tool được gửi tới nhà cung cấp LLM */
    bool on = wifi_link(NULL, 0, &dbm);
    cJSON_AddBoolToObject(wifi, "connected", on);
    if (on) cJSON_AddStringToObject(wifi, "signal", dbm >= -60 ? "strong" : dbm >= -70 ? "medium" : "weak");
    cJSON_AddStringToObject(o, "screen", panel_screen());
    player_t p;
    player_get(&p);
    if (p.on) {
        cJSON *m = cJSON_AddObjectToObject(o, "music");
        cJSON_AddStringToObject(m, "title", p.track.title);
        cJSON_AddStringToObject(m, "artist", p.track.artist);
        cJSON_AddBoolToObject(m, "paused", p.paused);
        if (p.error[0]) cJSON_AddStringToObject(m, "problem", p.error);
    } else cJSON_AddNullToObject(o, "music");
    cJSON *list = cJSON_AddArrayToObject(o, "timers");
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", i + 1);
        cJSON_AddStringToObject(t, "name", countdown[i].text);
        cJSON_AddNumberToObject(t, "left_seconds", countdown_left(i));
        cJSON_AddBoolToObject(t, "paused", countdown[i].held != 0);
        cJSON_AddItemToArray(list, t);
    }
    if (alert_active()) {
        const char *at, *text;
        bool count;
        alert_get(&at, &text, &count);
        cJSON *a = cJSON_AddObjectToObject(o, "alert");
        cJSON_AddStringToObject(a, "kind", count ? "timer" : "reminder");
        cJSON_AddStringToObject(a, "at", at);
        cJSON_AddStringToObject(a, "text", text);
    } else cJSON_AddNullToObject(o, "alert");
    return tool_print(o);
}

const tool_t TOOL_PANEL[] = {
    { "self.get_device_status",
      "Current state of this panel: volume, brightness, wake word, do not disturb, Wi-Fi signal, open screen, music, running timers with their ids and seconds left, "
      "and any ringing alert. Use it to answer questions about the panel, including how long a timer has left.",
      OBJECT(""), get_status },
    { "self.audio_speaker.set_volume",
      "Set the speaker volume. Pass `volume` for an exact level, or `delta` for \"louder\"/\"quieter\" (use 15 when the user gives no amount). "
      "Pass exactly one. No need to read the status first.",
      OBJECT(INT("volume", 0, 100) "," INT("delta", -100, 100)), set_volume },
    { "self.screen.set_brightness",
      "Set the screen brightness. Pass `brightness` for an exact level, or `delta` for \"brighter\"/\"dimmer\" (use 20 when the user gives no amount). "
      "Pass exactly one.",
      OBJECT(INT("brightness", 5, 100) "," INT("delta", -100, 100)), set_brightness },
    { "self.screen.open", "Show a screen on the panel. Only when the user asks to see or open it.",
      NEEDS("screen", "\"screen\":{\"type\":\"string\"}"), open_screen, add_screens },
    { "self.screen.sleep", "Dim the panel to its clock screen once this conversation ends. Also call `handle_exit_intent` in the same turn.",
      OBJECT(""), sleep_screen },
    { "self.wake_word.set_enabled",
      "Turn listening for the wake word on or off. When it is off, the user has to tap the microphone to talk.",
      NEEDS("enabled", BOOL("enabled")), set_wake_word },
    { "self.do_not_disturb.set",
      "Turn do not disturb on or off. While it is on, reminders show silently; alarms and timers still ring. "
      "Pass `minutes` only if the user says how long; otherwise it lasts until the end time set on the panel, normally 06:00.",
      NEEDS("enabled", BOOL("enabled") "," INT("minutes", 1, 1440)), set_quiet },
    { 0 }
};
