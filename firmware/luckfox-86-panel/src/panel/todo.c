#include "todo.h"
#include "cJSON.h"
#include "log.h"
#include "lunar.h"
#include "storage.h"
#include "utf8.h"
#include <stdlib.h>
#include <string.h>

#define FILE_MAX 12288                        /* đủ TODOS việc, kể cả khi mọi ký tự đều phải thêm dấu \\ */

static todo_t item[TODOS];
const todo_t *const todo = item;
int todo_open, todo_count, todo_rev;
bool todo_saved = true;

static int last_id;
static bool persist;

/* ---- lưu: một dòng JSON, việc đã xong có thêm "day" ---- */

static void changed(void)
{
    todo_rev++;
    if (!persist) return;
    cJSON *list = cJSON_CreateArray();
    for (int i = 0; i < todo_count; i++) {
        cJSON *o = cJSON_CreateObject();
        cJSON_AddNumberToObject(o, "id", item[i].id);
        cJSON_AddStringToObject(o, "text", item[i].text);
        if (i >= todo_open) cJSON_AddNumberToObject(o, "day", item[i].day);
        cJSON_AddItemToArray(list, o);
    }
    char *s = cJSON_PrintUnformatted(list);
    todo_saved = s && store_set_str("todos", s);
    free(s);
    cJSON_Delete(list);
}

static void insert(int i, todo_t t)
{
    memmove(&item[i + 1], &item[i], sizeof(item[0]) * (size_t)(todo_count++ - i));
    item[i] = t;
}

static todo_t take(int i)
{
    todo_t t = item[i];
    memmove(&item[i], &item[i + 1], sizeof(item[0]) * (size_t)(--todo_count - i));
    return t;
}

void todo_load(void)
{
    static char s[FILE_MAX];
    const cJSON *o;
    persist = true;
    todo_open = todo_count = 0;
    store_get_str("todos", s, sizeof(s));
    if (!s[0]) return;
    cJSON *list = cJSON_Parse(s);
    if (!cJSON_IsArray(list)) log_line("file việc cần làm hỏng, bỏ qua");
    cJSON_ArrayForEach(o, list) {
        const cJSON *id = cJSON_GetObjectItemCaseSensitive(o, "id"), *day = cJSON_GetObjectItemCaseSensitive(o, "day");
        const char *text = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "text"));
        if (todo_count == TODOS || !text || !text[0] || !cJSON_IsNumber(id) || id->valueint < 1) continue;
        todo_t t = { .id = id->valueint, .day = cJSON_IsNumber(day) ? day->valueint : 0 };
        utf8_append(t.text, sizeof(t.text), text);
        insert(day ? todo_count : todo_open++, t);
        if (t.id > last_id) last_id = t.id;
    }
    cJSON_Delete(list);
    todo_rev++;
}

/* ---- thêm, xong, bỏ ---- */

int todo_add(const char *text)
{
    if (todo_open == TODOS) return -1;
    bool full = todo_count == TODOS;
    todo_t oldest = item[TODOS - 1];
    if (full) todo_count--;
    todo_t t = { .id = ++last_id };
    utf8_append(t.text, sizeof(t.text), text);
    insert(todo_open++, t);
    changed();
    if (todo_saved) return todo_open - 1;
    take(--todo_open);
    if (full) insert(todo_count, oldest);
    changed();
    return -2;
}

int todo_find(int id)
{
    for (int i = 0; i < todo_count; i++) if (item[i].id == id) return i;
    return -1;
}

int todo_left(void)
{
    int n = 0;
    for (int i = 0; i < todo_open; i++) n += !item[i].ticked;
    return n;
}

void todo_tick(int i, uint32_t ticked) { item[i].ticked = ticked; }

void todo_finish(int i)
{
    todo_t t = take(i);
    t.ticked = 0;
    t.day = day_today();
    insert(--todo_open, t);
    changed();
}

int todo_redo(int i)
{
    todo_t t = take(i);
    t.day = 0;
    insert(todo_open++, t);
    changed();
    return todo_open - 1;
}

void todo_mark(int i, bool done)
{
    if (done && i < todo_open) todo_finish(i);
    else if (!done && i >= todo_open) todo_redo(i);
    else if (!done && item[i].ticked) { item[i].ticked = 0; todo_rev++; }
}

void todo_remove(int i)
{
    take(i);
    if (i < todo_open) todo_open--;
    changed();
}

void todo_tidy(void)
{
    int day = day_today(), n = todo_open;
    bool dated = false;
    if (!day) return;
    for (int i = todo_open; i < todo_count; i++) {
        if (item[i].day && item[i].day != day) continue;
        dated |= !item[i].day;
        item[n] = item[i];
        item[n++].day = day;
    }
    if (n == todo_count && !dated) return;
    todo_count = n;
    changed();
}
