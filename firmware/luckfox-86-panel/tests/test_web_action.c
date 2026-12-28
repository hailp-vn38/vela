#include "web_action.h"
#include "cJSON.h"
#include "countdown.h"
#include "reminder.h"
#include "slogan.h"
#include "todo.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static const char *run(const char *json)
{
    cJSON *o = cJSON_Parse(json);
    const char *e = web_action(o);
    cJSON_Delete(o);
    return e ? e : "ok";
}
#define IS(json, want) do { const char *e = run(json); if (strcmp(e, want)) { printf("FAIL %s:%d: %s -> %s\n", __FILE__, __LINE__, json, e); fails++; } } while (0)

/* Giờ địa phương sau now chừng ấy giây, viết theo fmt */
static const char *local(long after, const char *fmt)
{
    static char s[2][24];
    static int k;
    time_t t = time(NULL) + after;
    struct tm tm;
    localtime_r(&t, &tm);
    k = !k;
    strftime(s[k], sizeof(s[k]), fmt, &tm);
    return s[k];
}

static void timers(void)
{
    IS("{\"action\":\"timer_start\"}", "bad_request");
    IS("{\"action\":\"timer_start\",\"seconds\":0}", "bad_request");
    IS("{\"action\":\"timer_start\",\"seconds\":10801}", "bad_request");
    IS("{\"action\":\"timer_start\",\"seconds\":60,\"name\":5}", "bad_request");
    IS("{\"action\":\"timer_start\",\"seconds\":60,\"name\":\"0123456789012345678901234567890123456789012345678901234567890123\"}", "too_long");
    CHECK(countdown_count() == 0);
    IS("{\"action\":\"timer_start\",\"seconds\":60,\"name\":\"Luộc\\ntrứng\"}", "ok");
    IS("{\"action\":\"timer_start\",\"seconds\":90,\"name\":\"  \"}", "ok");
    CHECK(!strcmp(countdown[0].text, "Luộc trứng") && !strcmp(countdown[1].text, "Hẹn giờ") && countdown_left(1) == 90);
    IS("{\"action\":\"timer_start\",\"seconds\":60}", "ok");
    IS("{\"action\":\"timer_start\",\"seconds\":60}", "full");
    IS("{\"action\":\"timer_pause\",\"id\":2}", "bad_request");
    IS("{\"action\":\"timer_pause\",\"id\":0,\"paused\":true}", "bad_request");
    IS("{\"action\":\"timer_pause\",\"id\":2,\"paused\":true}", "ok");
    IS("{\"action\":\"timer_pause\",\"id\":2,\"paused\":true}", "ok");          /* bấm hai lần không thành chạy tiếp */
    CHECK(countdown[1].held && !countdown[0].held);
    IS("{\"action\":\"timer_pause\",\"id\":2,\"paused\":false}", "ok");
    CHECK(!countdown[1].held);
    IS("{\"action\":\"timer_cancel\",\"id\":2}", "ok");
    IS("{\"action\":\"timer_cancel\",\"id\":2}", "gone");
    CHECK(countdown_count() == 2);
    IS("{\"action\":\"timer_start\",\"seconds\":60}", "ok");              /* vào đúng chỗ vừa trống */
    IS("{\"action\":\"timer_cancel\",\"id\":2}", "gone");
    CHECK(countdown[1].on && countdown[1].id == 4);
}

static void reminders(void)
{
    char s[256];
    time_t now = time(NULL);
    reminder_load();
    IS("{\"action\":\"reminder_add\",\"time\":\"07:00\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\" \",\"time\":\"07:00\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"24:00\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00:00\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"days\":128}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"days\":1,\"date\":\"2036-01-01\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"date\":\"2036-02-31\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"date\":\"2020-01-01\"}", "past");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"date\":\"2038-02-01\"}", "bad_request");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\",\"wake\":1}", "bad_request");
    CHECK(reminder_count == 0);

    snprintf(s, sizeof(s), "{\"action\":\"reminder_add\",\"text\":\"Tắt bếp\",\"time\":\"%s\"}", local(120, "%H:%M"));
    IS(s, "ok");
    CHECK(reminder_count == 1 && reminder[0].at > now && reminder[0].at <= now + 121 && !reminder[0].days && !reminder[0].wake);
    snprintf(s, sizeof(s), "{\"action\":\"reminder_add\",\"text\":\"Hôm qua\",\"time\":\"%s\"}", local(-60, "%H:%M"));
    IS(s, "ok");                              /* giờ đã qua, không nói ngày: ngày mai */
    CHECK(reminder_count == 2 && reminder[1].at > now + 80000 && reminder[1].at < now + 86400);
    snprintf(s, sizeof(s), "{\"action\":\"reminder_add\",\"text\":\"Dậy\",\"time\":\"%s\",\"days\":127,\"wake\":true}", local(-60, "%H:%M"));
    IS(s, "ok");
    int daily = reminder[1].wake ? 1 : 2;
    CHECK(reminder_count == 3 && reminder[daily].days == EVERY_DAY && reminder[daily].wake && reminder[daily].at < now + 86400);
    snprintf(s, sizeof(s), "{\"action\":\"reminder_add\",\"text\":\"Xa\",\"time\":\"%s\",\"date\":\"%s\"}", local(864000, "%H:%M"), local(864000, "%Y-%m-%d"));
    IS(s, "ok");
    CHECK(reminder_count == 4 && reminder[3].at > now + 863900 && reminder[3].at <= now + 864000);

    int id = reminder[0].id;
    snprintf(s, sizeof(s), "{\"action\":\"reminder_remove\",\"id\":%d}", id);
    IS(s, "ok");
    IS(s, "gone");
    CHECK(reminder_count == 3 && reminder_find(id) < 0);
    /* không ghi được ra file: không thêm, không bớt, số cũ còn nguyên */
    char block[512];
    snprintf(block, sizeof(block), "%s/.vela_reminders.tmp", getenv("HOME"));
    CHECK(!mkdir(block, 0700));
    id = reminder[1].id;
    time_t at = reminder[1].at;
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\"}", "unsaved");
    snprintf(s, sizeof(s), "{\"action\":\"reminder_remove\",\"id\":%d}", id);
    IS(s, "unsaved");
    CHECK(reminder_count == 3 && reminder_find(id) == 1 && reminder[1].at == at);
    rmdir(block);
    IS(s, "ok");
    CHECK(reminder_count == 2);
    while (reminder_count < REMINDERS) reminder_add(now + 1000, 0, false, "x");
    IS("{\"action\":\"reminder_add\",\"text\":\"x\",\"time\":\"07:00\"}", "full");
}

static void todos(void)
{
    char s[256], block[512];
    todo_load();
    IS("{\"action\":\"todo_add\"}", "bad_request");
    IS("{\"action\":\"todo_add\",\"text\":\"  \"}", "bad_request");
    snprintf(s, sizeof(s), "{\"action\":\"todo_add\",\"text\":\"%0*d\"}", TODO_TEXT, 1);
    IS(s, "too_long");
    IS("{\"action\":\"todo_add\",\"text\":\"Mua\\nsữa\"}", "ok");
    IS("{\"action\":\"todo_add\",\"text\":\"Tưới cây\"}", "ok");
    CHECK(todo_open == 2 && !strcmp(todo[0].text, "Mua sữa") && todo[0].id == 1);
    IS("{\"action\":\"todo_done\",\"id\":1}", "bad_request");
    IS("{\"action\":\"todo_done\",\"id\":9,\"done\":true}", "gone");
    IS("{\"action\":\"todo_done\",\"id\":1,\"done\":true}", "ok");
    IS("{\"action\":\"todo_done\",\"id\":1,\"done\":true}", "ok");          /* bấm hai lần không thành làm lại */
    CHECK(todo_open == 1 && todo_count == 2 && todo[1].id == 1);
    IS("{\"action\":\"todo_done\",\"id\":1,\"done\":false}", "ok");
    CHECK(todo_open == 2 && todo[1].id == 1);
    int rev = todo_rev;
    todo_tick(0, 5);                          /* vừa chạm trên panel, trang web bỏ dấu */
    IS("{\"action\":\"todo_done\",\"id\":2,\"done\":false}", "ok");
    CHECK(todo_open == 2 && !todo[0].ticked && todo[0].id == 2 && todo_rev != rev);
    snprintf(block, sizeof(block), "%s/.vela_todos.tmp", getenv("HOME"));
    CHECK(!mkdir(block, 0700));
    IS("{\"action\":\"todo_add\",\"text\":\"x\"}", "unsaved");
    CHECK(todo_open == 2);
    IS("{\"action\":\"todo_done\",\"id\":1,\"done\":true}", "memory_only");
    CHECK(todo_open == 1);
    rmdir(block);
    IS("{\"action\":\"todo_remove\",\"id\":2}", "ok");
    IS("{\"action\":\"todo_remove\",\"id\":2}", "gone");
    CHECK(!todo_open && todo_count == 1);
    while (todo_open < TODOS) todo_add("x");
    IS("{\"action\":\"todo_add\",\"text\":\"x\"}", "full");
}

static void slogans(void)
{
    char s[600] = "{\"action\":\"slogan\",\"text\":\"";
    IS("{\"action\":\"slogan\"}", "bad_request");
    IS("{\"action\":\"slogan\",\"text\":5}", "bad_request");
    IS("{\"action\":\"slogan\",\"text\":\"  Nhà là\\nnơi để về \"}", "ok");
    CHECK(!strcmp(slogan_get(), "Nhà là nơi để về"));
    for (int i = 0; i < SLOGAN_CHARS; i++) strcat(s, "ề");
    strcat(s, "\"}");
    IS(s, "ok");
    CHECK(strlen(slogan_get()) == SLOGAN_CHARS * 3);
    strcpy(s + strlen(s) - 2, "ề\"}");
    IS(s, "too_long");
    CHECK(strlen(slogan_get()) == SLOGAN_CHARS * 3);
    IS("{\"action\":\"slogan\",\"text\":\"  \"}", "ok");
    CHECK(!slogan_get()[0]);
}

int main(void)
{
    setenv("TZ", "ICT-7", 1);
    tzset();
    IS("{}", "bad_request");
    IS("{\"action\":\"khac\"}", "bad_request");
    IS("{\"action\":\"scenery_refresh\"}", "bad_request");      /* đang tắt */
    timers();
    reminders();
    todos();
    slogans();
    printf(fails ? "web_action: %d lỗi\n" : "web_action: ok\n", fails);
    return fails != 0;
}
