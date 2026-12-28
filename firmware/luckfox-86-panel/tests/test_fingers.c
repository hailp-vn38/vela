#include "fingers.h"
#include <stdio.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static fingers_t f = { .swipe = SWIPE_NONE };

static void put(int slot, int x, int y)
{
    fingers_feed(&f, FEV_ABS, FABS_SLOT, slot);
    fingers_feed(&f, FEV_ABS, FABS_X, x);
    fingers_feed(&f, FEV_ABS, FABS_Y, y);
}
static void id(int slot, int v) { fingers_feed(&f, FEV_ABS, FABS_SLOT, slot); fingers_feed(&f, FEV_ABS, FABS_ID, v); }
static void frame(void) { fingers_feed(&f, FEV_SYN, FSYN_REPORT, 0); }
static void lift(void) { id(0, -1); id(1, -1); id(2, -1); fingers_feed(&f, FEV_KEY, FBTN_TOUCH, 0); frame(); }

/* Hai ngón cùng đặt ở (200, 300) và (400, 340), đi (dx1, dy1) và (dx2, dy2) trong 10 khung */
static int drag(int dx1, int dy1, int dx2, int dy2)
{
    int got = SWIPE_NONE;
    id(0, 7);
    id(1, 8);
    for (int i = 0; i <= 10; i++) {
        put(0, 200 + dx1 * i / 10, 300 + dy1 * i / 10);
        put(1, 400 + dx2 * i / 10, 340 + dy2 * i / 10);
        frame();
        int s = fingers_swipe(&f);
        if (s != SWIPE_NONE) { CHECK(got == SWIPE_NONE); got = s; }      /* mỗi cú chỉ báo một lần */
    }
    CHECK(fingers_taken(&f));
    lift();
    CHECK(!fingers_taken(&f));
    return got;
}

/* Kiểu A: mỗi khung liệt kê lại các ngón */
static void list(int n, int x, int y)
{
    for (int i = 0; i < n; i++) {
        fingers_feed(&f, FEV_ABS, FABS_X, x + 150 * i);
        fingers_feed(&f, FEV_ABS, FABS_Y, y);
        fingers_feed(&f, FEV_ABS, FABS_ID, i);
        fingers_feed(&f, FEV_SYN, FSYN_MT_REPORT, 0);
    }
    if (!n) fingers_feed(&f, FEV_SYN, FSYN_MT_REPORT, 0);
    frame();
}

int main(void)
{
    CHECK(drag(0, -200, 0, -180) == SWIPE_UP);
    CHECK(drag(0, 200, 0, 180) == SWIPE_DOWN);
    CHECK(drag(-200, 20, -200, 30) == SWIPE_LEFT);
    CHECK(drag(200, 0, 180, -20) == SWIPE_RIGHT);
    CHECK(drag(0, 60, 0, 60) == SWIPE_NONE);          /* chưa đủ xa */
    CHECK(drag(-150, 0, 150, 0) == SWIPE_NONE);       /* xòe */
    CHECK(drag(0, 0, 250, 0) == SWIPE_NONE);          /* một ngón đứng yên */
    CHECK(drag(150, 150, 150, 150) == SWIPE_NONE);    /* chéo */

    /* một ngón: không can thiệp */
    id(0, 1); put(0, 100, 600); frame();
    put(0, 100, 100); frame();
    CHECK(!fingers_taken(&f) && fingers_swipe(&f) == SWIPE_NONE);
    /* ngón thứ hai tới sau, rồi nhấc một ngón: vẫn giữ quyền tới khi nhấc hết, và không tính là vuốt */
    id(1, 2); put(1, 300, 100); frame();
    CHECK(fingers_taken(&f));
    id(1, -1); frame();
    put(0, 100, 400); frame();
    CHECK(fingers_taken(&f) && fingers_swipe(&f) == SWIPE_NONE);
    id(1, 3); put(1, 300, 400); frame();
    put(0, 100, 600); put(1, 300, 600); frame();
    CHECK(fingers_swipe(&f) == SWIPE_NONE);
    lift();

    /* ba ngón: hủy; slot ngoài bảng thì bỏ qua */
    id(0, 1); put(0, 100, 100); id(1, 2); put(1, 200, 100); id(2, 3); put(2, 300, 100); id(9, 4); put(9, 1, 1); frame();
    put(0, 100, 400); put(1, 200, 400); put(2, 300, 400); frame();
    CHECK(fingers_taken(&f) && fingers_swipe(&f) == SWIPE_NONE);
    lift();

    /* mất sự kiện: coi như đã nhấc tay */
    id(0, 1); put(0, 100, 100); id(1, 2); put(1, 200, 100); frame();
    fingers_feed(&f, FEV_SYN, FSYN_DROPPED, 0); frame();
    CHECK(!fingers_taken(&f));

    f = (fingers_t){ .swipe = SWIPE_NONE };
    list(1, 200, 500);
    CHECK(!fingers_taken(&f));
    list(2, 200, 500);
    CHECK(fingers_taken(&f));
    list(2, 200, 380);
    CHECK(fingers_swipe(&f) == SWIPE_UP);
    list(1, 200, 380);
    CHECK(fingers_taken(&f));
    list(0, 0, 0);
    CHECK(!fingers_taken(&f));

    printf(fails ? "fingers: %d lỗi\n" : "fingers: ok\n", fails);
    return fails != 0;
}
