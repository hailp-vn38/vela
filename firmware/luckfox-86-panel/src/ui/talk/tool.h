/* Phần chung của các tệp tool_*.c, mỗi tệp một nhóm tool. Người ngoài dùng device_tools.h */
#ifndef TOOL_H
#define TOOL_H
#include "cJSON.h"
#include <stdbool.h>
#include <stddef.h>

typedef struct {
    const char *name, *description, *schema;
    char *(*run)(const cJSON *args);          /* trả câu hoặc JSON cho LLM, do malloc; NULL chỉ khi đã gọi tool_wait() */
    void (*fill)(cJSON *schema);              /* thêm vào schema phần chỉ biết lúc chạy; có thể NULL */
} tool_t;
/* Mỗi bảng kết thúc bằng một dòng trống */
extern const tool_t TOOL_PANEL[], TOOL_TIMER[], TOOL_REMINDER[], TOOL_TODO[], TOOL_MUSIC[], TOOL_DAY[];

/* ---- câu trả lời ---- */
#define TOOL_TEXT 512                         /* câu của tool_say(), tool_fail() dài hơn thì bị cắt */
char *tool_say(const char *fmt, ...);
char *tool_fail(const char *fmt, ...);        /* như trên, và đánh dấu tool báo lỗi */
char *tool_print(cJSON *o);                   /* xóa o */
char *tool_wait(char *(*poll)(bool late));    /* phải đợi mạng: device_tools_poll() gọi poll tới khi nó trả lời; late: đã đợi quá lâu */
#define TOOL_UNSAVED " Nhưng chưa lưu được, khởi động lại panel sẽ mất thay đổi này."      /* thay đổi chỉ nằm trong bộ nhớ */
extern const char *const WEEKDAY[7];          /* 0 = thứ hai */

/* ---- tham số ---- */
typedef enum { ARG_NONE, ARG_OK, ARG_BAD } arg_t;
arg_t int_arg(const cJSON *args, const char *key, int min, int max, int *out);
arg_t bool_arg(const cJSON *args, const char *key, bool *out);
const char *str_arg(const cJSON *args, const char *key);                  /* NULL = không có */
bool text_arg(const cJSON *args, char *out, size_t cap);                  /* tham số text, đã làm sạch; false = rỗng */
char *parse_day(const char *s, int *day);     /* YYYY-MM-DD; trả câu báo lỗi, hoặc NULL */

/* ---- schema ---- */
#define OBJECT(props) "{\"type\":\"object\",\"properties\":{" props "},\"additionalProperties\":false}"
#define NEEDS(name, props) "{\"type\":\"object\",\"properties\":{" props "},\"required\":[\"" name "\"],\"additionalProperties\":false}"
#define INT(name, min, max) "\"" name "\":{\"type\":\"integer\",\"minimum\":" #min ",\"maximum\":" #max "}"
#define STR(name, text) "\"" name "\":{\"type\":\"string\",\"description\":\"" text "\"}"
#define BOOL(name) "\"" name "\":{\"type\":\"boolean\"}"
#define ANY_INT(name) "\"" name "\":{\"type\":\"integer\"}"
#endif
