/* Lưới ghim: mặc định, chuyển từ khóa cũ, đặt theo ô vừa chạm, lưu và đọc lại, file hỏng */
#include "pin_grid.h"
#include "storage.h"
#include <stdio.h>
#include <stdlib.h>

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #c); exit(1); } } while (0)

static int count(void) { int n = 0; for (int i = 0; i < PINS; i++) n += pin_at[i] >= 0; return n; }
static int spare(void) { int n = 0; for (int k = 0; k < 16; k++) n += pin_free(k); return n; }

int main(void)
{
    pin_load();                               /* chưa lưu gì */
    CHECK(count() == 5 && spare() == 1 && pin_free(11));
    CHECK(pin_place(PIN_CALENDAR, 11) == 11);
    CHECK(pin_place(PIN_WEATHER, 11) == -1);

    pin_set(PIN_MUSIC, -1);
    CHECK(spare() == 3);
    CHECK(pin_place(PIN_WEATHER, 15) == 14);  /* chạm ô bên phải: lùi sang trái cho vừa */
    CHECK(pin_place(PIN_WEATHER, 11) == -1);
    pin_set(PIN_VOLUME, -1);
    CHECK(pin_place(PIN_VOLUME, 8) == 0);     /* chạm giữa cột */
    CHECK(pin_place(PIN_WEATHER, 4) == -1);   /* không tràn sang hàng khác */
    pin_set(PIN_CALENDAR, 12);
    pin_load();
    CHECK(pin_at[PIN_CALENDAR] == 12 && pin_at[PIN_MUSIC] == -1 && pin_at[PIN_VOLUME] == -1 && pin_at[PIN_TIMER] == 2);

    for (int i = 0; i < PINS; i++) pin_set(i, -1);
    pin_load();
    CHECK(count() == 0 && spare() == 16);     /* bỏ hết thì không quay về mặc định */
    for (int i = 0; i < PINS; i++) for (int k = 0; k < 16; k++) if (pin_place(i, k) >= 0) { pin_set(i, pin_place(i, k)); break; }
    int before[PINS];
    for (int i = 0; i < PINS; i++) before[i] = pin_at[i];
    pin_load();                               /* lưới đầy vẫn lưu đủ */
    for (int i = 0; i < PINS; i++) CHECK(pin_at[i] == before[i]);

    CHECK(store_set_str("pin_cells", "0:0 1:0 99:3 3:7 2:15 5"));       /* đè nhau, mục lạ, tràn lưới, cụt */
    pin_load();
    CHECK(count() == 2 && pin_at[PIN_VOLUME] == 0 && pin_at[PIN_WAKE] == 7);

    CHECK(store_remove("pin_cells") && store_set_int("pins", 63));      /* mặc định của bản cũ */
    pin_load();
    CHECK(count() == 6 && spare() == 0 && pin_at[PIN_TIMER] == 2 && pin_at[PIN_WAKE] == 10 && pin_at[PIN_REST] == 11 && pin_at[PIN_MUSIC] == 14);
    store_set_int("pins", 1 << 8 | 1 << 9 | 1 << 7);                    /* Tin tức bị bỏ, Im lặng giữ lại */
    pin_load();
    CHECK(count() == 2 && pin_at[PIN_REMINDER] == 0 && pin_at[PIN_QUIET] == 2);
    puts("pin_grid ok");
    return 0;
}
