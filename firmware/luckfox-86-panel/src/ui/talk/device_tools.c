#include "device_tools.h"
#include "lunar.h"
#include "mono.h"
#include "tool.h"
#include "utf8.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define WAIT_MS 8000                          /* server bỏ một lần gọi tool sau thời gian dài hơn thế này */

static const tool_t *const GROUP[] = { TOOL_PANEL, TOOL_TIMER, TOOL_REMINDER, TOOL_TODO, TOOL_MUSIC, TOOL_DAY };
#define GROUPS (sizeof(GROUP) / sizeof(*GROUP))

static bool failed;                           /* tool đang chạy báo lỗi */
static char *(*waiting)(bool late);           /* tool đang đợi mạng */
static int64_t wait_from;

/* ---- câu trả lời ---- */

static char *format(const char *fmt, va_list a)
{
    char s[TOOL_TEXT];
    vsnprintf(s, sizeof(s), fmt, a);
    return strdup(s);
}

char *tool_say(const char *fmt, ...)
{
    va_list a;
    va_start(a, fmt);
    char *s = format(fmt, a);
    va_end(a);
    return s;
}

char *tool_fail(const char *fmt, ...)
{
    va_list a;
    va_start(a, fmt);
    char *s = format(fmt, a);
    va_end(a);
    failed = true;
    return s;
}

char *tool_print(cJSON *o)
{
    char *s = cJSON_PrintUnformatted(o);
    cJSON_Delete(o);
    return s;
}

char *tool_wait(char *(*poll)(bool late))
{
    waiting = poll;
    wait_from = mono_ms();
    return NULL;
}

const char *const WEEKDAY[7] = { "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật" };

/* ---- tham số ---- */

arg_t int_arg(const cJSON *args, const char *key, int min, int max, int *out)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(args, key);
    if (!v || cJSON_IsNull(v)) return ARG_NONE;
    if (!cJSON_IsNumber(v) || v->valuedouble < min || v->valuedouble > max || v->valuedouble != (int)v->valuedouble) return ARG_BAD;
    *out = (int)v->valuedouble;
    return ARG_OK;
}

arg_t bool_arg(const cJSON *args, const char *key, bool *out)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(args, key);
    if (!v || cJSON_IsNull(v)) return ARG_NONE;
    *out = cJSON_IsTrue(v);
    return cJSON_IsBool(v) ? ARG_OK : ARG_BAD;
}

const char *str_arg(const cJSON *args, const char *key)
{
    return cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(args, key));
}

bool text_arg(const cJSON *args, char *out, size_t cap) { return utf8_clean(out, cap, str_arg(args, "text")); }

char *parse_day(const char *s, int *day)
{
    *day = day_parse(s);
    if (!*day) return tool_fail("date phải có dạng YYYY-MM-DD, từ năm 1901 đến 2099.");
    return *day < 0 ? tool_fail("Không có ngày %s.", s) : NULL;
}

/* ---- bảng tool ---- */

char *device_tools_list(void)
{
    cJSON *list = cJSON_CreateArray();
    for (size_t g = 0; g < GROUPS; g++) for (const tool_t *tool = GROUP[g]; tool->name; tool++) {
        cJSON *t = cJSON_CreateObject();
        cJSON_AddStringToObject(t, "name", tool->name);
        cJSON_AddStringToObject(t, "description", tool->description);
        cJSON *schema = cJSON_Parse(tool->schema);
        if (tool->fill) tool->fill(schema);
        cJSON_AddItemToObject(t, "inputSchema", schema);
        cJSON_AddItemToArray(list, t);
    }
    return tool_print(list);
}

char *device_tools_run(const char *name, const char *args, bool *error)
{
    failed = false;
    cJSON *a = cJSON_Parse(args);
    char *text = NULL;
    bool found = false;
    for (size_t g = 0; g < GROUPS && !found; g++) for (const tool_t *t = GROUP[g]; t->name && !found; t++)
        if ((found = !strcmp(name, t->name))) text = t->run(a);
    if (!found) text = tool_fail("Panel không có tool này.");
    cJSON_Delete(a);
    *error = failed;
    return text;
}

char *device_tools_poll(bool *error)
{
    failed = false;
    char *text = waiting(mono_ms() - wait_from >= WAIT_MS);
    if (text) waiting = NULL;
    *error = failed;
    return text;
}
