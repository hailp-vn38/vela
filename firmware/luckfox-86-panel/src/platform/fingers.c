#include "fingers.h"
#include <stdlib.h>

#define PULL 90                               /* cả hai ngón cùng đi chừng này px */

static int min(int a, int b) { return a < b ? a : b; }
static int max(int a, int b) { return a > b ? a : b; }

/* Phần hai mép cùng đi về một phía; chụm, xòe hoặc một ngón đứng yên thì bằng 0 */
static int along(int a, int b)
{
    if (a > 0 && b > 0) return min(a, b);
    return a < 0 && b < 0 ? max(a, b) : 0;
}

/* Hết một khung: đếm ngón và xét cú vuốt */
static void settle(fingers_t *f)
{
    int n = 0;
    span_t s = { 0 };
    for (int i = 0; i < FINGERS_MAX; i++) {
        if (!f->at[i].down) continue;
        int x = f->at[i].x, y = f->at[i].y;
        s = n++ ? (span_t){ min(s.x1, x), min(s.y1, y), max(s.x2, x), max(s.y2, y) } : (span_t){ x, y, x, y };
    }
    if (!n) { f->pair = f->spent = f->taken = false; return; }
    if (n >= 2) f->taken = true;
    if (f->spent) return;
    if (n > 2 || (n < 2 && f->pair)) { f->spent = true; return; }
    if (n < 2) return;
    if (!f->pair) { f->pair = true; f->from = s; return; }
    int dx = along(s.x1 - f->from.x1, s.x2 - f->from.x2), dy = along(s.y1 - f->from.y1, s.y2 - f->from.y2);
    if (abs(dx) >= PULL && abs(dx) * 2 > abs(dy) * 3) f->swipe = dx < 0 ? SWIPE_LEFT : SWIPE_RIGHT;
    else if (abs(dy) >= PULL && abs(dy) * 2 > abs(dx) * 3) f->swipe = dy < 0 ? SWIPE_UP : SWIPE_DOWN;
    else return;                              /* chưa đủ xa, hoặc đang chéo */
    f->spent = true;
}

static void lift(fingers_t *f, int from) { for (int i = from; i < FINGERS_MAX; i++) f->at[i].down = false; }

void fingers_feed(fingers_t *f, int type, int code, int value)
{
    bool known = f->slot >= 0 && f->slot < FINGERS_MAX;
    if (type == FEV_KEY && code == FBTN_TOUCH && !value) lift(f, 0);
    else if (type == FEV_ABS && code == FABS_SLOT) f->slot = value;
    else if (type == FEV_ABS && known) {
        if (code == FABS_ID) f->at[f->slot].down = value >= 0;
        else if (code == FABS_X) { f->at[f->slot].x = value; f->placed = true; }
        else if (code == FABS_Y) { f->at[f->slot].y = value; f->placed = true; }
    } else if (type == FEV_SYN && code == FSYN_MT_REPORT) {
        if (f->placed && known) f->at[f->slot++].down = true;
        f->placed = false;
        f->listed = true;
    } else if (type == FEV_SYN && code == FSYN_DROPPED) lift(f, 0);
    else if (type == FEV_SYN && code == FSYN_REPORT) {
        if (f->listed) { lift(f, f->slot); f->slot = 0; }
        f->listed = f->placed = false;
        settle(f);
    }
}

bool fingers_taken(const fingers_t *f) { return f->taken; }

int fingers_swipe(fingers_t *f)
{
    int s = f->swipe;
    f->swipe = SWIPE_NONE;
    return s;
}
