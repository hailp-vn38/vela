#include "mcp.h"
#include "cJSON.h"
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static char *tools;
static char session_id[SESSION_MAX];
static uint32_t session;                      /* id của server đếm lại từ 1 ở mỗi phiên, nên phải biết kết quả thuộc phiên nào */
static voice_tool_t waiting;                  /* args != NULL: đang chờ chạy */
static char *finished;

static char *print(cJSON *o)
{
    char *s = cJSON_PrintUnformatted(o);
    cJSON_Delete(o);
    return s;
}

/* Bọc payload vào message của giao thức thoại; body nằm ở key ("result" hoặc "error") */
static char *reply(double id, const char *key, cJSON *body)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "type", "mcp");
    cJSON_AddStringToObject(o, "session_id", session_id);
    cJSON *p = cJSON_AddObjectToObject(o, "payload");
    cJSON_AddStringToObject(p, "jsonrpc", "2.0");
    cJSON_AddNumberToObject(p, "id", id);
    cJSON_AddItemToObject(p, key, body);
    return print(o);
}

static char *refuse(double id, int code, const char *text)
{
    cJSON *e = cJSON_CreateObject();
    cJSON_AddNumberToObject(e, "code", code);
    cJSON_AddStringToObject(e, "message", text);
    return reply(id, "error", e);
}

static cJSON *welcome(void)
{
    cJSON *r = cJSON_CreateObject();
    cJSON_AddStringToObject(r, "protocolVersion", "2024-11-05");
    cJSON_AddObjectToObject(cJSON_AddObjectToObject(r, "capabilities"), "tools");
    cJSON *info = cJSON_AddObjectToObject(r, "serverInfo");
    cJSON_AddStringToObject(info, "name", "luckfox-86-panel");
    cJSON_AddStringToObject(info, "version", "1");
    return r;
}

static void drop_waiting(void)
{
    free(waiting.args);
    waiting.args = NULL;
}

static char *request(const cJSON *p)
{
    const cJSON *id = cJSON_GetObjectItemCaseSensitive(p, "id"), *params = cJSON_GetObjectItemCaseSensitive(p, "params");
    const char *method = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(p, "method"));
    if (!cJSON_IsNumber(id) || !method) return NULL;         /* thông báo: không trả lời */
    if (!strcmp(method, "initialize")) return reply(id->valuedouble, "result", welcome());
    if (!strcmp(method, "tools/list")) {
        cJSON *r = cJSON_CreateObject();
        cJSON_AddRawToObject(r, "tools", tools ? tools : "[]");
        return reply(id->valuedouble, "result", r);
    }
    if (strcmp(method, "tools/call")) return refuse(id->valuedouble, -32601, "Method not found");
    const char *name = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(params, "name"));
    const cJSON *args = cJSON_GetObjectItemCaseSensitive(params, "arguments");
    if (!name || strlen(name) >= sizeof(waiting.name) || (args && !cJSON_IsObject(args)))
        return refuse(id->valuedouble, -32602, "Invalid params");
    drop_waiting();                           /* server đã bỏ lệnh trước vì quá giờ */
    waiting.session = session;
    waiting.id = id->valuedouble;
    strcpy(waiting.name, name);
    waiting.args = args ? cJSON_PrintUnformatted(args) : strdup("{}");
    return NULL;
}

void mcp_set_tools(char *list) { tools = list; }

void mcp_open(const char *id)
{
    pthread_mutex_lock(&mu);
    session++;
    snprintf(session_id, sizeof(session_id), "%s", id);
    drop_waiting();
    free(finished);
    finished = NULL;
    pthread_mutex_unlock(&mu);
}

char *mcp_handle(const char *json)
{
    cJSON *o = cJSON_Parse(json);
    pthread_mutex_lock(&mu);
    char *r = request(cJSON_GetObjectItemCaseSensitive(o, "payload"));
    pthread_mutex_unlock(&mu);
    cJSON_Delete(o);
    return r;
}

char *mcp_take(void)
{
    pthread_mutex_lock(&mu);
    char *r = finished;
    finished = NULL;
    pthread_mutex_unlock(&mu);
    return r;
}

bool mcp_next(voice_tool_t *call)
{
    pthread_mutex_lock(&mu);
    bool has = waiting.args != NULL;
    if (has) { *call = waiting; waiting.args = NULL; }
    pthread_mutex_unlock(&mu);
    return has;
}

void mcp_done(const voice_tool_t *call, const char *text, bool error)
{
    cJSON *r = cJSON_CreateObject(), *part = cJSON_CreateObject();
    cJSON_AddStringToObject(part, "type", "text");
    cJSON_AddStringToObject(part, "text", text);
    cJSON_AddItemToArray(cJSON_AddArrayToObject(r, "content"), part);
    cJSON_AddBoolToObject(r, "isError", error);
    pthread_mutex_lock(&mu);
    if (call->session == session) {
        free(finished);
        finished = reply(call->id, "result", r);
    } else cJSON_Delete(r);                   /* phiên gọi nó đã đóng */
    pthread_mutex_unlock(&mu);
}
