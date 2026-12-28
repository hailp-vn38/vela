/* Tool việc cần làm */
#include "tool.h"
#include "todo.h"
#include <string.h>

static const char *unsaved(void) { return todo_saved ? "" : TOOL_UNSAVED; }

/* Việc mà lệnh nói tới, trong khoảng [from, to) của danh sách; -1 thì *err là câu báo lỗi */
static int pick_todo(const cJSON *args, int from, int to, char **err)
{
    int id = 0, i;
    arg_t a = int_arg(args, "id", 1, 1000000000, &id);
    if (a == ARG_BAD) *err = tool_fail("id phải là số nguyên.");
    else if (from == to) *err = tool_fail("Không có việc nào như vậy trong danh sách.");
    else if (a == ARG_NONE && to - from > 1) *err = tool_fail("Có %d việc, cần id. Gọi self.todo.list để xem.", to - from);
    else if (a == ARG_NONE) return from;
    else if ((i = todo_find(id)) >= from && i < to) return i;
    else *err = tool_fail("Không có việc %d. Gọi self.todo.list để xem id.", id);
    return -1;
}

/* Việc vừa chạm xong trên màn thì với trợ lý là đã xong. Trả false nếu all sai kiểu */
static bool todo_begin(const cJSON *args, bool *all)
{
    for (int i = todo_open - 1; i >= 0; i--) if (todo[i].ticked) todo_finish(i);
    todo_tidy();
    return bool_arg(args, "all", all) != ARG_BAD;
}

static char *add_todo(const cJSON *args)
{
    char text[TODO_TEXT];
    if (!text_arg(args, text, sizeof(text))) return tool_fail("Cần text: việc gì.");
    int i = todo_add(text);
    if (i == -1) return tool_fail("Đã đủ %d việc, phải làm xong hoặc bỏ bớt trước.", TODOS);
    if (i < 0) return tool_fail("Panel không lưu được, chưa thêm việc.");
    return tool_say("Đã thêm việc %d \"%s\". Còn %d việc.", todo[i].id, todo[i].text, todo_left());
}

static void add_todos(cJSON *o, const char *key, int from, int to)
{
    cJSON *list = cJSON_AddArrayToObject(o, key);
    for (int i = from; i < to; i++) {
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", todo[i].id);
        cJSON_AddStringToObject(t, "text", todo[i].text);
        cJSON_AddItemToArray(list, t);
    }
}

static char *list_todos(const cJSON *args)
{
    bool all;
    todo_begin(args, &all);
    cJSON *o = cJSON_CreateObject();
    add_todos(o, "to_do", 0, todo_open);
    add_todos(o, "done_today", todo_open, todo_count);
    return tool_print(o);
}

static char *complete_todo(const cJSON *args)
{
    char *err = NULL;
    bool all = false, done = true;
    if (!todo_begin(args, &all) || bool_arg(args, "done", &done) == ARG_BAD) return tool_fail("all, done phải là true hoặc false.");
    if (all && done && todo_open) {
        int n = todo_open;
        while (todo_open) todo_finish(0);
        return tool_say("Đã xong cả %d việc.%s", n, unsaved());
    }
    int i = done ? pick_todo(args, 0, todo_open, &err) : pick_todo(args, todo_open, todo_count, &err);
    if (i < 0) return err;
    char text[TODO_TEXT];
    strcpy(text, todo[i].text);
    todo_mark(i, done);
    return tool_say(done ? "Đã xong \"%s\". Còn %d việc.%s" : "Đã đưa \"%s\" về việc cần làm. Còn %d việc.%s", text, todo_left(), unsaved());
}

static char *remove_todo(const cJSON *args)
{
    char *err = NULL, text[TODO_TEXT];
    bool all = false;
    if (!todo_begin(args, &all)) return tool_fail("all phải là true hoặc false.");
    if (all && todo_open) {
        int n = todo_open;
        while (todo_open) todo_remove(0);
        return tool_say("Đã bỏ %d việc.%s", n, unsaved());
    }
    int i = pick_todo(args, 0, todo_open, &err);
    if (i < 0) return err;
    strcpy(text, todo[i].text);
    todo_remove(i);
    return tool_say("Đã bỏ việc \"%s\". Còn %d việc.%s", text, todo_left(), unsaved());
}

const tool_t TOOL_TODO[] = {
    { "self.todo.add",
      "Add one thing to the user's to-do list shown on this panel, such as shopping or chores. One call per thing. "
      "The list has no times and never rings: if the user gives a time, use `self.reminder.create`. Not for work you do yourself.",
      NEEDS("text", STR("text", "What to do, in the user's words.")), add_todo },
    { "self.todo.list", "The user's to-do list on this panel, with ids: what is left, and what was done today.", OBJECT(""), list_todos },
    { "self.todo.complete",
      "Mark a to-do as done, or `all` of them. `done` false puts a finished one back on the list. Omit `id` when only one matches; otherwise get it from `self.todo.list`.",
      OBJECT(ANY_INT("id") "," BOOL("done") "," BOOL("all")), complete_todo },
    { "self.todo.remove",
      "Delete an unfinished to-do the user no longer wants, or `all` of them. If they did it, use `self.todo.complete` instead. Omit `id` when only one is left.",
      OBJECT(ANY_INT("id") "," BOOL("all")), remove_todo },
    { 0 }
};
