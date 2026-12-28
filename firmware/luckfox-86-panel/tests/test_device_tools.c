/* Gọi từng tool như server gọi, với giao diện giả */
#include "alert.h"
#include "answer.h"
#include "backlight.h"
#include "cJSON.h"
#include "countdown.h"
#include "device_tools.h"
#include "lunar.h"
#include "pcm.h"
#include "player.h"
#include "quiet.h"
#include "reminder.h"
#include "speaker.h"
#include "todo.h"
#include "voice.h"
#include "wake_word.h"
#include "wifi.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int fails, alerts, bright = 100, slept, snoozed, from_level, to_level;
static char opened[16], answer[32], forecast[96];
static bool have_place, have_weather;
static wx_t wx;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

/* ---- giao diện và phần cứng giả ---- */
void answer_level(const char *number, const char *label, uint32_t color, int from, int to)
{
    (void)color;
    snprintf(answer, sizeof(answer), "%s %s", number, label);
    from_level = from;
    to_level = to;
}
bool alert_active(void) { return alerts > 0; }
void alert_close(void) { alerts--; }
bool alert_snooze(int minutes) { snoozed = minutes; alerts--; return true; }
void alert_get(const char **at, const char **text, bool *count) { *at = "Hết 10 phút"; *text = "Luộc trứng"; *count = true; }
int backlight_get(void) { return bright; }
void backlight_set(int pct, bool save) { (void)save; bright = pct; }
bool wifi_link(char *ssid, size_t cap, int *dbm) { if (ssid) snprintf(ssid, cap, "MangNha"); *dbm = -65; return true; }
bool panel_open(const char *s) { snprintf(opened, sizeof(opened), "%s", s); return true; }
const char *panel_screen(void) { return "home"; }
void panel_sleep(void) { slept = 1; }
void panel_music_found(void) { snprintf(opened, sizeof(opened), "found"); }
void panel_music(void) { snprintf(opened, sizeof(opened), "music"); }
bool panel_place(char *name, size_t cap) { snprintf(name, cap, "Hà Nội"); return have_place; }
const wx_t *panel_weather(int *hour, int *age) { *hour = 34; *age = 720; return have_weather ? &wx : NULL; }       /* dữ liệu lấy từ hôm qua, giờ là 10:00 */
void panel_show_forecast(const char *day, const char *text, int temp, wx_kind_t kind) { (void)kind; snprintf(forecast, sizeof(forecast), "%s|%s|%d", day, text, temp); }
bool pcm_out_open(int rate) { (void)rate; return true; }
bool pcm_out_write(const int16_t *s, int n) { (void)s; (void)n; return true; }
void pcm_out_close(void) {}
void pcm_out_abort(void) {}
void pcm_chime(const int16_t *s, int n) { (void)s; (void)n; }
bool pcm_in_open(void) { return false; }
void pcm_in_close(void) {}
bool pcm_in_read(int16_t *s, int n) { (void)s; (void)n; return false; }
bool wake_word_init(void) { return false; }
void wake_word_reset(void) {}
bool wake_word_feed(const int16_t *s, int n) { (void)s; (void)n; return false; }

static void run(int line, const char *name, const char *args, bool error, const char *part)
{
    bool e;
    char *t = device_tools_run(name, args, &e);
    while (!t) { usleep(5000); t = device_tools_poll(&e); }       /* tool đợi mạng tự hết giờ */
    if (e != error || !strstr(t, part)) { printf("FAIL %d: %s %s → %s\"%s\", cần \"%s\"\n", line, name, args, e ? "lỗi " : "", t, part); fails++; }
    free(t);
}
#define OK(name, args, part) run(__LINE__, "self." name, args, false, part)
#define BAD(name, args, part) run(__LINE__, "self." name, args, true, part)

/* Sai một mục là server bỏ cả danh sách: tên không trùng (kể cả sau khi đổi dấu chấm), schema đủ */
static void catalog(void)
{
    char *s = device_tools_list(), names[32][64];
    cJSON *list = cJSON_Parse(s), *t;
    int n = 0;
    cJSON_ArrayForEach(t, list) {
        const char *name = cJSON_GetStringValue(cJSON_GetObjectItem(t, "name"));
        const cJSON *schema = cJSON_GetObjectItem(t, "inputSchema"), *need;
        CHECK(name && strlen(name) < 64 && strlen(cJSON_GetStringValue(cJSON_GetObjectItem(t, "description"))) > 20);
        CHECK(!strcmp(cJSON_GetStringValue(cJSON_GetObjectItem(schema, "type")), "object"));
        cJSON_ArrayForEach(need, cJSON_GetObjectItem(schema, "required")) CHECK(cJSON_GetObjectItem(cJSON_GetObjectItem(schema, "properties"), need->valuestring));
        snprintf(names[n], sizeof(names[n]), "%s", name);
        for (char *c = names[n]; *c; c++) if (*c == '.') *c = '_';
        for (int i = 0; i < n; i++) CHECK(strcmp(names[i], names[n]));
        n++;
    }
    CHECK(n == 24);
    CHECK(strlen(s) < 10000);                  /* vừa một khung, không cần phân trang */
    cJSON_Delete(list);
    free(s);
}

static void levels(void)
{
    speaker_set_volume(60, true);
    OK("audio_speaker.set_volume", "{\"volume\":45}", "Âm lượng 45%.");
    CHECK(speaker_volume() == 45 && from_level == 60 && to_level == 45 && !strcmp(answer, "45% Âm lượng"));
    OK("audio_speaker.set_volume", "{\"delta\":15,\"volume\":null}", "60%");
    OK("audio_speaker.set_volume", "{\"delta\":100}", "100%");
    BAD("audio_speaker.set_volume", "{}", "đúng một");
    BAD("audio_speaker.set_volume", "{\"delta\":5,\"volume\":5}", "đúng một");
    BAD("audio_speaker.set_volume", "{\"volume\":101}", "0 đến 100");
    BAD("audio_speaker.set_volume", "{\"volume\":\"50\"}", "số nguyên");
    BAD("audio_speaker.set_volume", "{\"delta\":1.5}", "số nguyên");
    BAD("audio_speaker.set_volume", "[]", "đúng một");
    CHECK(speaker_volume() == 100);
    OK("screen.set_brightness", "{\"delta\":-100}", "Độ sáng 5%.");
    CHECK(bright == 5);
    BAD("screen.set_brightness", "{\"brightness\":0}", "5 đến 100");
}

static void music(void)
{
    BAD("music.control", "{\"action\":\"pause\"}", "Không có bài nào");
    BAD("music.play", "{\"query\":\" \"}", "Cần query");
    OK("get_device_status", "{}", "\"music\":null");
    BAD("music.play", "{\"number\":1}", "Chưa có kết quả");
    BAD("music.search", "{}", "Cần query");
    BAD("music.search", "{\"query\":\"khong co\"}", "Không tìm thấy bài nào cho \"khong co\"");
    BAD("music.search", "{\"query\":\"mat mang\"}", "kiểm tra kết nối mạng");
    OK("music.search", "{\"query\":\"mua\"}", "{\"songs\":[{\"number\":1,\"title\":\"Bài mua\",\"artist\":\"Ca sĩ\",\"length\":\"3:20\"},{\"number\":2");
    CHECK(!strcmp(opened, "found"));
    OK("get_device_status", "{}", "\"music\":null");       /* tìm thì chưa phát */
    BAD("music.play", "{\"number\":3}", "từ 1 đến 2");
    OK("music.play", "{\"number\":2}", "Sẽ phát \"Bài khac\" của Ca sĩ");
    CHECK(!strcmp(opened, "music"));
    BAD("music.play", "{\"query\":\"khong co\"}", "Không tìm thấy bài này");
    OK("music.play", "{\"query\":\"Lạc Trôi\"}", "Sẽ phát \"Bài Lạc Trôi\" của Ca sĩ");
    BAD("music.control", "{\"action\":\"dance\"}", "action phải là");
    OK("music.control", "{\"action\":\"pause\"}", "tạm dừng");
    OK("music.control", "{\"action\":\"resume\"}", "phát tiếp");
    OK("music.control", "{\"action\":\"stop\"}", "Đã tắt nhạc");
    OK("get_device_status", "{}", "\"music\":null");
}

static void screens(void)
{
    OK("screen.open", "{\"screen\":\"calendar\"}", "màn lịch");
    CHECK(!strcmp(opened, "calendar"));
    OK("screen.open", "{\"screen\":\"reminder\"}", "màn lời nhắc");
    CHECK(!strcmp(opened, "reminder"));
    OK("screen.open", "{\"screen\":\"calendar\"}", "màn lịch");
    char *list = device_tools_list();
    CHECK(strstr(list, "\"enum\":[\"home\",\"apps\",\"pins\",\"weather\",\"timer\",\"calendar\",\"reminder\",\"todo\",\"music\",\"news\",\"settings\"]"));
    free(list);
    BAD("screen.open", "{\"screen\":\"wifi\"}", "screen phải là");
    BAD("screen.open", "{}", "screen phải là");
    CHECK(!strcmp(opened, "calendar"));
    OK("screen.sleep", "{}", "kết thúc");
    CHECK(slept);
    OK("wake_word.set_enabled", "{\"enabled\":false}", "micro");
    CHECK(!voice_wake_enabled());
    OK("wake_word.set_enabled", "{\"enabled\":true}", "Đã bật");
    CHECK(voice_wake_enabled());
    BAD("wake_word.set_enabled", "{\"enabled\":1}", "true hoặc false");
    BAD("reboot", "{}", "không có tool");
}

static void timers(void)
{
    BAD("timer.update", "{\"add_seconds\":60}", "Không có hẹn giờ nào");
    BAD("timer.cancel", "{\"all\":true}", "Không có hẹn giờ nào");
    BAD("timer.start", "{\"seconds\":10801}", "3 giờ");
    BAD("timer.start", "{}", "seconds");
    OK("timer.start", "{\"seconds\":600,\"name\":\"Luộc trứng\"}", "Hẹn giờ 1 \"Luộc trứng\" còn 10:00.");
    CHECK(!strcmp(answer, "10:00 Luộc trứng") && from_level == 0 && to_level == 100);
    OK("timer.update", "{\"add_seconds\":300}", "còn 15:00.");
    CHECK(from_level == 100 && to_level == 100);
    BAD("timer.update", "{\"add_seconds\":-900}", "còn 900 giây");
    BAD("timer.update", "{}", "Cần add_seconds");
    OK("timer.update", "{\"paused\":true}", "đang dừng, còn 15:00");
    OK("timer.update", "{\"paused\":true}", "đang dừng");
    OK("timer.update", "{\"paused\":false}", "\" còn 15:00");
    OK("timer.start", "{\"seconds\":5400}", "Hẹn giờ 2 \"Hẹn giờ\" còn 1:30:00.");
    CHECK(!strcmp(answer, "1h30 Hẹn giờ"));
    BAD("timer.cancel", "{}", "cần id: 1 \"Luộc trứng\" còn 15:00, 2 \"Hẹn giờ\" còn 1:30:00.");
    BAD("timer.cancel", "{\"id\":3}", "Không có hẹn giờ 3");
    BAD("timer.cancel", "{\"id\":4}", "từ 1 đến 3");
    OK("timer.start", "{\"seconds\":5,\"name\":\"một cái tên thật dài thật dài thật dài thật dài thật dài thật dài\"}", "Hẹn giờ 3");
    CHECK(cJSON_IsString(cJSON_CreateString(countdown[2].text)) && strlen(countdown[2].text) <= 63);
    BAD("timer.start", "{\"seconds\":60}", "Đã đủ 3 hẹn giờ: 1 ");
    OK("get_device_status", "{}", "{\"id\":1,\"name\":\"Luộc trứng\",\"left_seconds\":900,\"paused\":false}");
    OK("timer.cancel", "{\"id\":1}", "Đã hủy hẹn giờ 1 \"Luộc trứng\".");
    CHECK(countdown_count() == 2);
    OK("timer.cancel", "{\"all\":true}", "Đã hủy 2");
    CHECK(!countdown_count());

    BAD("alert.dismiss", "{}", "Không có chuông");
    alerts = 1;
    BAD("alert.dismiss", "{\"snooze_minutes\":0}", "1 đến 180");
    OK("alert.dismiss", "{\"snooze_minutes\":10}", "Sẽ nhắc lại \"Luộc trứng\" sau 10 phút.");
    CHECK(snoozed == 10 && !alerts);
    alerts = 2;
    OK("get_device_status", "{}", "\"alert\":{\"kind\":\"timer\",\"at\":\"Hết 10 phút\",\"text\":\"Luộc trứng\"}");
    OK("alert.dismiss", "{}", "Còn chuông khác");
    OK("alert.dismiss", "{}", "Đã tắt chuông \"Luộc trứng\".");
    CHECK(!alerts);
}

static struct tm at(int i) { struct tm tm; localtime_r(&reminder[i].at, &tm); return tm; }

static void reminders(void)
{
    time_t now = time(NULL);
    char args[160], day[16];
    struct tm tm;
    BAD("reminder.cancel", "{}", "chưa có lời nhắc");
    BAD("reminder.cancel", "{\"all\":true}", "chưa có lời nhắc");
    BAD("reminder.create", "{\"in_minutes\":5}", "Cần text");
    BAD("reminder.create", "{\"text\":\"x\",\"in_minutes\":5,\"wake_up\":1}", "true hoặc false");
    BAD("reminder.create", "{\"text\":\"x\"}", "Cần in_minutes hoặc time");
    BAD("reminder.create", "{\"text\":\"x\",\"date\":\"tomorrow\"}", "mấy giờ");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"24:00\"}", "HH:MM");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"7h\"}", "HH:MM");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"07:00\",\"date\":\"mai\"}", "YYYY-MM-DD");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"07:00\",\"date\":\"2024-01-01\"}", "đã qua");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"07:00\",\"repeat\":\"mon;tue\"}", "repeat phải");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"07:00\",\"repeat\":\"daily\",\"date\":\"today\"}", "không dùng date");
    BAD("reminder.create", "{\"text\":\"x\",\"time\":\"07:00\",\"in_minutes\":5}", "không đi cùng");
    CHECK(!reminder_count);

    OK("reminder.create", "{\"text\":\"Dậy thôi\",\"time\":\"06:30\",\"repeat\":\"weekdays\",\"wake_up\":true}", "Báo thức ");
    CHECK(reminder_count == 1 && reminder[0].wake && reminder[0].days == 31);
    OK("reminder.list", "{}", "\"wake_up\":true");
    OK("reminder.update", "{\"wake_up\":false}", "Lời nhắc ");
    CHECK(!reminder[0].wake);
    reminder_remove(0);
    OK("reminder.create", "{\"text\":\"Tắt bếp\",\"in_minutes\":30}", "\"Tắt bếp\": ");
    CHECK(reminder[0].at >= now + 1800 && reminder[0].at <= now + 1802 && !reminder[0].days);
    OK("reminder.update", "{\"text\":\"Tắt bếp ga\"}", "\"Tắt bếp ga\": ");
    BAD("reminder.update", "{}", "khác với hiện tại");
    OK("reminder.cancel", "{}", "Đã bỏ lời nhắc \"Tắt bếp ga\".");

    OK("reminder.create", "{\"text\":\"Mang ô\",\"time\":\"07:00\",\"date\":\"tomorrow\"}", " lúc 07:00.");
    time_t next = now + 86400;
    localtime_r(&next, &tm);
    CHECK(at(0).tm_mday == tm.tm_mday && at(0).tm_hour == 7);
    OK("reminder.update", "{\"time\":\"08:30\"}", " lúc 08:30.");             /* giữ ngày */
    CHECK(at(0).tm_mday == tm.tm_mday);
    BAD("reminder.update", "{\"date\":\"2098-12-25\"}", "2037");             /* time_t trên bo có 32 bit */
    OK("reminder.update", "{\"date\":\"2036-12-25\"}", "Thứ năm, 25/12/2036 lúc 08:30.");      /* giữ giờ */
    OK("reminder.cancel", "{}", "Đã bỏ");

    /* giờ vừa qua: không nói ngày thì mai, nói đúng thứ hôm nay thì tuần sau, nói "today" thì lỗi */
    static const char *const DAY[7] = { "sun", "mon", "tue", "wed", "thu", "fri", "sat" };
    localtime_r(&now, &tm);
    snprintf(day, sizeof(day), "%02d:%02d", tm.tm_hour, tm.tm_min);
    snprintf(args, sizeof(args), "{\"text\":\"a\",\"time\":\"%s\"}", day);
    OK("reminder.create", args, "lúc");
    CHECK(reminder[0].at > now + 80000 && reminder[0].at < now + 90000);
    snprintf(args, sizeof(args), "{\"text\":\"b\",\"time\":\"%s\",\"date\":\"%s\"}", day, DAY[tm.tm_wday]);
    OK("reminder.create", args, "lúc");
    CHECK(reminder[1].at > now + 6 * 86400);
    snprintf(args, sizeof(args), "{\"text\":\"c\",\"time\":\"%s\",\"date\":\"today\"}", day);
    BAD("reminder.create", args, "đã qua");
    BAD("reminder.cancel", "{}", "Có 2 lời nhắc, cần id");
    BAD("reminder.cancel", "{\"id\":999}", "Không có lời nhắc 999");
    OK("reminder.cancel", "{\"all\":true}", "Đã bỏ 2 lời nhắc.");

    OK("reminder.create", "{\"text\":\"Uống thuốc\",\"time\":\"18:00\",\"repeat\":\"daily\"}", "lặp lại hằng ngày.");
    next = reminder[0].at;
    OK("reminder.cancel", "{\"next_only\":true}", "hằng ngày");
    CHECK(reminder[0].at > next + 80000);
    OK("reminder.update", "{\"repeat\":\"mon, thu\"}", "lúc 18:00, lặp lại T2 T5.");
    OK("reminder.update", "{\"time\":\"19:15\"}", "lúc 19:15, lặp lại T2 T5.");
    OK("reminder.update", "{\"in_minutes\":10}", "T2 T5");
    CHECK(reminder[0].at <= now + 602 && reminder[0].clock == 19 * 60 + 15);
    CHECK(reminder_due(0, now + 700));
    OK("reminder.list", "{}", "lặp lại T2 T5\",\"ringing\":true}]}");
    OK("reminder.update", "{\"repeat\":\"none\"}", "lúc 19:15.");
    CHECK(!reminder[0].ringing && !reminder[0].days);
    BAD("reminder.cancel", "{\"next_only\":true}", "một lần");
    while (reminder_count < REMINDERS) reminder_add(now + 9999, 0, false, "x");
    BAD("reminder.create", "{\"text\":\"x\",\"in_minutes\":5}", "Đã đủ 16");
    OK("reminder.cancel", "{\"all\":true}", "Đã bỏ 16");
    OK("reminder.list", "{}", "\"reminders\":[]");
}

static void todos(void)
{
    char args[64];
    todo_load();
    BAD("todo.add", "{}", "Cần text");
    BAD("todo.add", "{\"text\":\" \"}", "Cần text");
    BAD("todo.complete", "{}", "Không có việc nào");
    BAD("todo.complete", "{\"all\":true}", "Không có việc nào");
    BAD("todo.remove", "{\"all\":1}", "true hoặc false");
    OK("todo.list", "{}", "{\"to_do\":[],\"done_today\":[]}");
    OK("todo.add", "{\"text\":\"Mua\\nsữa\"}", "\"Mua sữa\". Còn 1 việc.");
    OK("todo.complete", "{}", "Đã xong \"Mua sữa\". Còn 0 việc.");
    OK("todo.list", "{}", "\"done_today\":[{\"id\":1,\"text\":\"Mua sữa\"}]");
    BAD("todo.remove", "{\"id\":1}", "Không có việc");         /* đã xong thì không bỏ được */
    OK("todo.complete", "{\"done\":false}", "Đã đưa \"Mua sữa\" về việc cần làm. Còn 1 việc.");
    OK("todo.add", "{\"text\":\"Đổ rác\"}", "Còn 2 việc.");
    BAD("todo.complete", "{}", "Có 2 việc, cần id");
    BAD("todo.complete", "{\"id\":99}", "Không có việc 99");
    BAD("todo.complete", "{\"id\":\"1\"}", "số nguyên");
    todo_tick(0, 5);                          /* vừa chạm trên màn, còn hoàn tác được */
    snprintf(args, sizeof(args), "{\"id\":%d}", todo[1].id);
    OK("todo.remove", args, "Đã bỏ việc \"Đổ rác\". Còn 0 việc.");
    CHECK(!todo_open && todo_count == 1);
    while (todo_open < TODOS) todo_add("x");
    BAD("todo.add", "{\"text\":\"y\"}", "Đã đủ");
    OK("todo.complete", "{\"all\":true}", "Đã xong cả 32 việc.");
    todo_add("x");
    todo_add("x");
    OK("todo.remove", "{\"all\":true}", "Đã bỏ 2 việc.");
    CHECK(!todo_open);
}

static void status(void)
{
    bool e;
    char *t = device_tools_run("self.get_device_status", "{}", &e);
    CHECK(strstr(t, "\"volume\":100,\"brightness\":5,\"wake_word\":true,\"do_not_disturb\":false,\"wifi\":{\"connected\":true,\"signal\":\"medium\"},\"screen\":\"home\",\"music\":null,\"timers\":[],\"alert\":null"));
    CHECK(!strstr(t, "MangNha"));             /* tên mạng không rời panel */
    free(t);
}

static void quiet(void)
{
    BAD("do_not_disturb.set", "{}", "true hoặc false");
    BAD("do_not_disturb.set", "{\"enabled\":true,\"minutes\":0}", "1 đến 1440");
    OK("do_not_disturb.set", "{\"enabled\":true}", "đến 06:00.");
    CHECK(quiet_on());
    OK("get_device_status", "{}", "\"do_not_disturb\":true");
    OK("do_not_disturb.set", "{\"enabled\":true,\"minutes\":120}", "Đã bật");
    OK("reminder.create", "{\"text\":\"Tắt bếp\",\"in_minutes\":30}", "không kêu chuông");
    OK("reminder.update", "{\"wake_up\":true}", "Báo thức");
    CHECK(!strstr(device_tools_run("self.reminder.update", "{\"text\":\"Dậy\"}", &(bool){ false }), "không kêu"));
    OK("reminder.cancel", "{}", "Đã bỏ");
    OK("do_not_disturb.set", "{\"enabled\":false}", "Đã tắt");
    CHECK(!quiet_on());
}

static void weather(void)
{
    BAD("weather.get", "{}", "chưa chọn nơi");
    CHECK(!strcmp(opened, "weather"));
    have_place = true;
    BAD("weather.get", "{}", "Chưa lấy được");
    have_weather = true;
    wx.offset = 7 * 3600;
    wx.start = (time_t)(day_number(2026, 12, 22) - day_number(1970, 1, 1)) * 86400 - wx.offset;
    wx.hours = 5 * 24;
    wx.days = 5;
    for (int i = 0; i < wx.hours; i++) wx.hour[i] = (wx_hour_t){ .temp = i % 24, .chance = 10, .kind = WX_CLOUDY };
    for (int d = 0; d < wx.days; d++) wx.day[d] = (wx_day_t){ .high = 20 + d, .low = 10 + d, .kind = WX_CLOUDY };
    wx.hour[24 + 15].kind = wx.hour[24 + 17].kind = WX_DRIZZLE;
    wx.hour[48 + 23].kind = WX_HEAVY;
    wx.day[2].kind = WX_HEAVY;
    OK("weather.get", "{}", "\"date\":\"2026-12-23\",\"weekday\":\"Thứ tư\",\"now\":10,\"high\":21,\"low\":11,\"summary\":\"Nhiều mây. Mưa từ 15:00 đến 18:00\",\"rain\":[\"15:00-18:00\"],\"hours\":[{\"at\":\"12:00\",\"temp\":12,\"rain_chance\":10}");
    CHECK(!strcmp(forecast, "Hôm nay|Nhiều mây. Mưa từ 15:00 đến 18:00|10"));
    OK("weather.get", "{\"day\":1}", "\"rain\":[\"23:00-24:00\"],\"hours\":[{\"at\":\"00:00\"");
    CHECK(!strcmp(forecast, "Ngày mai|Mưa to, 12 đến 22 độ|22"));
    OK("weather.get", "{\"day\":3}", "\"rain\":[]");
    CHECK(!strncmp(forecast, "Thứ bảy, 26/12|", 15));
    BAD("weather.get", "{\"day\":4}", "Chưa có dự báo");
    BAD("weather.get", "{\"day\":8}", "0 đến 7");
}

static void calendar(void)
{
    OK("calendar.lookup", "{\"date\":\"2027-02-06\"}", "\"weekday\":\"Thứ bảy\",\"lunar\":{\"day\":1,\"month\":1,\"leap_month\":false,\"year\":\"Đinh Mùi\"");
    OK("calendar.lookup", "{\"date\":\"2027-02-06\"}", "\"event\":\"Mùng 1 Tết\"");
    OK("calendar.lookup", "{\"lunar\":\"15/7\"}", "\"event\":\"Vu Lan\"");
    OK("calendar.lookup", "{\"lunar\":\"30/2\"}", "\"day\":30,\"month\":2");
    OK("calendar.lookup", "{}", "\"days_from_today\":0");
    BAD("calendar.lookup", "{\"date\":\"2027-02-30\"}", "Không có ngày 2027-02-30");
    BAD("calendar.lookup", "{\"date\":\"6/2/2027\"}", "YYYY-MM-DD");
    BAD("calendar.lookup", "{\"lunar\":\"31/7\"}", "15/7");
    BAD("calendar.lookup", "{\"lunar\":\"1/1\",\"date\":\"2027-02-06\"}", "một trong hai");
}

int main(void)
{
    player_start(NULL);
    catalog(); levels(); screens(); music(); timers(); reminders(); todos(); status(); quiet(); weather(); calendar();
    printf(fails ? "device_tools: %d lỗi\n" : "device_tools: ok\n", fails);
    fflush(stdout);
    _exit(fails != 0);                       /* không exit(): luồng nhạc đang chờ đọc giữ khóa của FILE, glibc 2.39 trở lên treo ở đó */
}
