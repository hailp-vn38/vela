#include "protocol.h"
#include "cJSON.h"
#include <stdio.h>
#include <string.h>

const char HELLO_JSON[] =
    "{\"type\":\"hello\",\"version\":1,\"transport\":\"websocket\","
    "\"audio_params\":{\"format\":\"opus\",\"sample_rate\":16000,\"channels\":1,\"frame_duration\":60},"
    "\"features\":{\"mcp\":true,\"aec\":false,\"direct_tts\":true}}";

static const char *str(const cJSON *o, const char *key)
{
    const char *s = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, key));
    return s ? s : "";
}

static void command(cJSON *o, const char *session_id, char *out, size_t cap)
{
    cJSON_AddStringToObject(o, "session_id", session_id);
    if (!cJSON_PrintPreallocated(o, out, (int)cap, 0)) out[0] = 0;
    cJSON_Delete(o);
}

void msg_listen_start(const char *session_id, char *out, size_t cap)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "type", "listen");
    cJSON_AddStringToObject(o, "state", "start");
    cJSON_AddStringToObject(o, "mode", "auto");
    command(o, session_id, out, cap);
}

void msg_abort(const char *session_id, char *out, size_t cap)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "type", "abort");
    command(o, session_id, out, cap);
}

void msg_direct_speech(const char *session_id, const char *text, char *out, size_t cap)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "type", "direct_speech");
    cJSON_AddStringToObject(o, "request_id", "panel");
    cJSON_AddStringToObject(o, "text", text);
    command(o, session_id, out, cap);
}

static msg_type_t tts_type(const char *state)
{
    if (!strcmp(state, "start")) return MSG_TTS_START;
    if (!strcmp(state, "sentence_start")) return MSG_TTS_SENTENCE;
    if (!strcmp(state, "stop")) return MSG_TTS_STOP;
    return MSG_IGNORED;
}

void msg_parse(const char *json, msg_t *m)
{
    memset(m, 0, sizeof(*m));
    cJSON *o = cJSON_Parse(json);
    const char *type = str(o, "type");
    if (!strcmp(type, "hello")) m->type = MSG_HELLO;
    else if (!strcmp(type, "stt")) m->type = MSG_STT;
    else if (!strcmp(type, "llm")) m->type = MSG_LLM;
    else if (!strcmp(type, "mcp")) m->type = MSG_MCP;
    else if (!strcmp(type, "tts")) m->type = tts_type(str(o, "state"));
    if (!strcmp(type, "tts") && !strcmp(str(o, "outcome"), "rejected")) m->type = MSG_SPEECH_REJECTED;
    snprintf(m->session_id, sizeof(m->session_id), "%s", str(o, "session_id"));
    utf8_append(m->text, sizeof(m->text), str(o, "text"));
    cJSON_Delete(o);
}

int ota_parse(const char *json, ota_t *o)
{
    memset(o, 0, sizeof(*o));
    cJSON *root = cJSON_Parse(json);
    const cJSON *ws = cJSON_GetObjectItemCaseSensitive(root, "websocket");
    const cJSON *act = cJSON_GetObjectItemCaseSensitive(root, "activation");
    const char *url = str(ws, "url"), *token = str(ws, "token");
    int ok = strlen(url) < sizeof(o->ws_url) && strlen(token) < sizeof(o->token)
             && !strpbrk(token, "\r\n");                  /* token đi vào header HTTP */
    if (ok) {
        strcpy(o->ws_url, url);
        strcpy(o->token, token);
        snprintf(o->code, sizeof(o->code), "%s", str(act, "code"));
    }
    cJSON_Delete(root);
    return ok && (o->ws_url[0] || o->code[0]) ? 0 : -1;
}

bool enroll_code(const char *stt, char *code, size_t cap)
{
    static const char HEAD[] = "Mã kết nối: ";
    if (strncmp(stt, HEAD, sizeof(HEAD) - 1)) return false;
    stt += sizeof(HEAD) - 1;
    size_t n = strspn(stt, "0123456789");
    if (n < 4 || n >= cap) return false;
    snprintf(code, cap, "%.*s", (int)n, stt);
    return true;
}

void utf8_append(char *dst, size_t cap, const char *s)
{
    size_t have = strlen(dst), n = strlen(s), room = cap - have - 1;
    if (n > room) {
        n = room;
        while (n && ((unsigned char)s[n] & 0xc0) == 0x80) n--;
    }
    memcpy(dst + have, s, n);
    dst[have + n] = 0;
}
