#include "todo.h"
#include "lunar.h"
#include "storage.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static bool is(int i, const char *text) { return i < todo_count && !strcmp(todo[i].text, text); }
static void forget_all(void) { while (todo_count) todo_remove(0); }

static void order(void)
{
    CHECK(todo_add("Mua sữa") == 0 && todo_add("Đóng tiền điện") == 1 && todo_add("Gửi xe") == 2);
    int id = todo[1].id;
    todo_tick(1, 5);                          /* còn hoàn tác được: vẫn ở chỗ cũ nhưng không tính là còn */
    CHECK(todo_open == 3 && todo_left() == 2);
    todo_tick(1, 0);
    CHECK(todo_left() == 3);
    todo_tick(1, 5);
    todo_finish(1);
    CHECK(todo_open == 2 && todo_count == 3 && todo_left() == 2 && todo_find(id) == 2 && !todo[2].ticked);
    todo_finish(0);                           /* xong sau thì đứng trên */
    CHECK(is(0, "Gửi xe") && is(1, "Mua sữa") && is(2, "Đóng tiền điện") && todo_open == 1);
    todo_tick(0, 5);                          /* bỏ dấu từ trang web hay giọng nói: màn phải vẽ lại */
    int rev = todo_rev;
    todo_mark(0, false);
    CHECK(!todo[0].ticked && todo_rev != rev && todo_open == 1);
    todo_mark(0, false);
    todo_mark(1, true);                       /* đã đúng thì thôi */
    CHECK(todo_open == 1 && is(1, "Mua sữa"));
    CHECK(todo_redo(2) == 1 && is(1, "Đóng tiền điện") && todo_open == 2 && todo[1].id == id);
    CHECK(todo_redo(2) == 2 && is(2, "Mua sữa") && todo_open == 3);
    todo_finish(0);
    todo_remove(2);
    CHECK(todo_open == 2 && todo_count == 2);
    todo_remove(0);
    CHECK(todo_open == 1 && is(0, "Mua sữa") && todo_find(id) == -1);
    forget_all();
}

static void full(void)
{
    char big[301] = "";
    for (int i = 0; i < 100; i++) strcat(big, "ố");           /* 3 byte mỗi chữ, 127 không chia hết cho 3 */
    CHECK(todo_add(big) == 0 && strlen(todo[0].text) == 126);
    todo_finish(0);
    while (todo_count < TODOS) todo_add("x");
    CHECK(todo_open == TODOS - 1);
    CHECK(todo_add("y") == TODOS - 1 && todo_open == TODOS && todo_count == TODOS);      /* việc đã xong nhường chỗ */
    CHECK(todo_add("z") == -1);
    todo_finish(0);
    CHECK(todo_count == TODOS && todo_open == TODOS - 1 && todo_redo(TODOS - 1) == TODOS - 1);
    forget_all();
}

static void saving(void)
{
    char tmp[512], s[128];
    todo_load();
    CHECK(!todo_count);
    todo_add("Nói \"alô\" \\ mẹ");
    todo_add("Đổ rác");
    todo_add("Lau bếp");
    todo_finish(1);
    todo_tick(0, 9);
    int id = todo[0].id, rev = todo_rev;
    todo_load();
    CHECK(todo_rev > rev && todo_open == 2 && todo_count == 3 && todo[0].id == id && !todo[0].ticked);
    CHECK(is(0, "Nói \"alô\" \\ mẹ") && is(1, "Lau bếp") && is(2, "Đổ rác") && todo[2].day);

    snprintf(tmp, sizeof(tmp), "%s/.vela_todos.tmp", getenv("HOME"));
    CHECK(!mkdir(tmp, 0700));                 /* chặn chỗ ghi */
    CHECK(todo_add("x") == -2 && todo_open == 2 && todo_count == 3);
    todo_remove(1);
    CHECK(!todo_saved);
    rmdir(tmp);
    char worst[TODO_TEXT] = "";
    memset(worst, '"', sizeof(worst) - 1);
    forget_all();
    while (todo_count < TODOS) todo_add(worst);
    for (int i = 0; i < 5; i++) todo_finish(0);
    int last = todo[TODOS - 6].id;
    CHECK(todo_saved);
    todo_load();
    CHECK(todo_count == TODOS && todo_open == TODOS - 5 && is(TODOS - 1, worst));
    forget_all();
    store_get_str("todos", s, sizeof(s));
    CHECK(!strcmp(s, "[]"));
    CHECK(todo[todo_add("x")].id > last);
    forget_all();
    store_set_str("todos", "[{\"id\":0,\"text\":\"x\"},{\"id\":3},{\"id\":4,\"text\":\"\"},5]");
    todo_load();
    CHECK(!todo_count);
    store_set_str("todos", "[{\"id\":1");
    todo_load();
    CHECK(!todo_count);
}

static void new_day(void)
{
    char s[256];
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    int day = day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    snprintf(s, sizeof(s), "[{\"id\":1,\"text\":\"còn\"},{\"id\":2,\"text\":\"chưa có giờ\",\"day\":0},{\"id\":3,\"text\":\"nay\",\"day\":%d},{\"id\":4,\"text\":\"qua\",\"day\":%d}]", day, day - 1);
    store_set_str("todos", s);
    todo_load();
    CHECK(todo_open == 1 && todo_count == 4);
    todo_tidy();
    CHECK(todo_open == 1 && todo_count == 3 && is(0, "còn") && is(1, "chưa có giờ") && is(2, "nay") && todo[1].day == day);
    int rev = todo_rev;
    todo_tidy();
    CHECK(todo_rev == rev);                   /* không có gì để dọn thì không ghi lại file */
    todo_load();
    CHECK(todo_count == 3);
    forget_all();
}

int main(void)
{
    order();
    full();
    saving();
    new_day();
    printf(fails ? "todo: %d lỗi\n" : "todo: ok\n", fails);
    return fails != 0;
}
