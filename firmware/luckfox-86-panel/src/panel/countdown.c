#include "countdown.h"
#include "lang.h"
#include <stdio.h>
#include <time.h>

static countdown_t slot[COUNTDOWNS];
const countdown_t *const countdown = slot;

static int64_t now_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

int countdown_start(int seconds, const char *text)
{
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (countdown[i].on) continue;
        static int last_id;
        slot[i] = (countdown_t){ .on = true, .id = ++last_id, .total = seconds, .end = now_ms() + (int64_t)seconds * 1000 };
        snprintf(slot[i].text, sizeof(slot[i].text), "%s", text);
        return i;
    }
    return -1;
}

int countdown_left(int i)
{
    const countdown_t *c = &countdown[i];
    int64_t ms = c->held ? c->held : c->end - now_ms();
    return c->on && ms > 0 ? (int)((ms + 999) / 1000) : 0;
}

void countdown_set(int i, int seconds)
{
    countdown_t *c = &slot[i];
    c->total += seconds - countdown_left(i);
    if (c->held) c->held = (int64_t)seconds * 1000;
    else c->end = now_ms() + (int64_t)seconds * 1000;
}

void countdown_hold(int i)
{
    countdown_t *c = &slot[i];
    int64_t now = now_ms();
    if (c->held) { c->end = now + c->held; c->held = 0; }
    else if (c->end > now) c->held = c->end - now;           /* vừa hết giờ thì để nó reo */
}

void countdown_cancel(int i) { slot[i].on = false; }
void countdown_pass(int i, int seconds) { slot[i].end -= (int64_t)seconds * 1000; }

int countdown_count(void)
{
    int n = 0;
    for (int i = 0; i < COUNTDOWNS; i++) n += countdown[i].on;
    return n;
}

int countdown_next(void)
{
    int best = -1;
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        bool held = countdown[i].held, best_held = best >= 0 && countdown[best].held;
        if (best < 0 || (held == best_held ? countdown_left(i) < countdown_left(best) : best_held)) best = i;
    }
    return best;
}

void countdown_text(int i, char *out, size_t cap)
{
    int s = i < 0 ? 0 : countdown_left(i);
    if (i < 0) out[0] = 0;
    else if (s < 3600) snprintf(out, cap, "%02d:%02d", s / 60, s % 60);
    else snprintf(out, cap, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60);
}

void countdown_name(int i, char *out, size_t cap)
{
    int more = countdown_count() - 1;
    if (i < 0) out[0] = 0;
    else if (countdown[i].held) snprintf(out, cap, tr("Đang dừng"));
    else if (more) snprintf(out, cap, "%s +%d", countdown[i].text, more);
    else snprintf(out, cap, "%s", countdown[i].text);
}
