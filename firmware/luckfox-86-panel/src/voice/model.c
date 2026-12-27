#include "model.h"
#include "log.h"
#include "utf8.h"
#include <pthread.h>
#include <stdio.h>
#include <string.h>

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static voice_state_t state;
static char notice[256];
static voice_fault_t fault;
static uint32_t fault_id;
static voice_link_t link_state;
static char link_text[256];
static voice_line_t lines[VOICE_LOG];
static int head, count;
static uint32_t version, next_id;
static int read_at = -1;

uint32_t voice_version(void)
{
    pthread_mutex_lock(&mu);
    uint32_t v = version;
    pthread_mutex_unlock(&mu);
    return v;
}

voice_state_t voice_get(char *out, size_t cap)
{
    pthread_mutex_lock(&mu);
    voice_state_t s = state;
    if (out) snprintf(out, cap, "%s", notice);
    pthread_mutex_unlock(&mu);
    return s;
}

voice_fault_t voice_fault(uint32_t *id)
{
    pthread_mutex_lock(&mu);
    voice_fault_t f = fault;
    *id = fault_id;
    pthread_mutex_unlock(&mu);
    return f;
}

int voice_lines(voice_line_t *out)
{
    pthread_mutex_lock(&mu);
    int n = count;
    for (int i = 0; i < n; i++) out[i] = lines[(head + i) % VOICE_LOG];
    pthread_mutex_unlock(&mu);
    return n;
}

int voice_reading(void)
{
    pthread_mutex_lock(&mu);
    int i = read_at;
    pthread_mutex_unlock(&mu);
    return i;
}

void model_read(int at)
{
    pthread_mutex_lock(&mu);
    if (read_at != at) { read_at = at; version++; }
    pthread_mutex_unlock(&mu);
}

voice_state_t model_current(void) { return voice_get(NULL, 0); }

void model_state(voice_state_t s)
{
    pthread_mutex_lock(&mu);
    if (state != s) { state = s; version++; }
    pthread_mutex_unlock(&mu);
}

void model_fault(voice_fault_t f, const char *text)
{
    if (f) log_line("thoại: lỗi %d, %s", f, text);
    pthread_mutex_lock(&mu);
    fault = f;
    if (f) fault_id++;
    notice[0] = 0;
    utf8_append(notice, sizeof(notice), text);
    version++;
    pthread_mutex_unlock(&mu);
}

void model_link(voice_link_t l, const char *text)
{
    pthread_mutex_lock(&mu);
    if (link_state != l || strcmp(link_text, text)) {
        link_state = l;
        snprintf(link_text, sizeof(link_text), "%s", text);
        version++;
    }
    pthread_mutex_unlock(&mu);
}

voice_link_t voice_link(char *text, size_t cap)
{
    pthread_mutex_lock(&mu);
    voice_link_t l = link_state;
    if (text) snprintf(text, cap, "%s", link_text);
    pthread_mutex_unlock(&mu);
    return l;
}

void model_add(bool from_user, const char *text)
{
    pthread_mutex_lock(&mu);
    if (count == VOICE_LOG) { head = (head + 1) % VOICE_LOG; count--; }
    voice_line_t *l = &lines[(head + count++) % VOICE_LOG];
    l->id = ++next_id;
    l->from_user = from_user;
    l->text[0] = 0;
    utf8_append(l->text, sizeof(l->text), text);
    version++;
    pthread_mutex_unlock(&mu);
}

void model_append(const char *text)
{
    pthread_mutex_lock(&mu);
    if (count) {
        voice_line_t *l = &lines[(head + count - 1) % VOICE_LOG];
        if (l->text[0]) utf8_append(l->text, sizeof(l->text), " ");
        utf8_append(l->text, sizeof(l->text), text);
        version++;
    }
    pthread_mutex_unlock(&mu);
}
