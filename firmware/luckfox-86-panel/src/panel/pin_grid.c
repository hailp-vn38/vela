#include "pin_grid.h"
#include "storage.h"
#include <stdio.h>
#include <string.h>

const pin_info_t PIN[PINS] = {
    [PIN_VOLUME]   = { "Âm lượng", "volume-high", 0x8fd3ff, 1, 4 },
    [PIN_BRIGHT]   = { "Độ sáng", "brightness-6", 0xffc15a, 1, 4 },
    [PIN_TIMER]    = { "Hẹn nhanh", "timer-sand", 0x7fe0b8, 2, 2 },
    [PIN_WAKE]     = { "Alexa", "microphone", 0x8fd3ff, 1, 1 },
    [PIN_REST]     = { "Nghỉ màn", "weather-night", 0xa78bff, 1, 1 },
    [PIN_MUSIC]    = { "Nhạc", "music", 0xff7a7f, 2, 1 },
    [PIN_WEATHER]  = { "Thời tiết", "weather-pouring", 0x8fd3ff, 2, 1 },
    [PIN_REMINDER] = { "Lời nhắc", "bell", 0xffc15a, 2, 1 },
    [PIN_QUIET]    = { "Im lặng", "moon-waning-crescent", 0xa78bff, 1, 1 },
    [PIN_CALENDAR] = { "Lịch", "calendar-month", 0xff8d5c, 1, 1 },
    [PIN_EXPLORE]  = { "Khám phá", "playlist-music", 0xff7a7f, 1, 1 },
    [PIN_SYSTEM]   = { "Hệ thống", "cog", 0xa78bff, 1, 1 },
};
#define DEFAULT "0:0 1:1 2:2 3:10 5:14"       /* chừa ô 11 để thấy dấu cộng */

int pin_at[PINS];

/* Các ô mà mục p chiếm khi đặt ở ô k; 0 = tràn ra ngoài lưới */
static unsigned area(pin_t p, int k)
{
    unsigned m = 0;
    if (k < 0 || k > 15 || k % 4 + PIN[p].w > 4 || k / 4 + PIN[p].h > 4) return 0;
    for (int r = 0; r < PIN[p].h; r++) m |= ((1u << PIN[p].w) - 1) << (k + 4 * r);
    return m;
}

static unsigned used(void)
{
    unsigned m = 0;
    for (int i = 0; i < PINS; i++) if (pin_at[i] >= 0) m |= area(i, pin_at[i]);
    return m;
}

static bool fits(pin_t p, int k) { unsigned a = area(p, k); return a && !(a & used()); }

bool pin_free(int cell) { return !(used() >> cell & 1); }

int pin_place(pin_t p, int cell)
{
    for (int r = 0; r < PIN[p].h; r++)
        for (int c = 0; c < PIN[p].w && c <= cell % 4; c++)
            if (fits(p, cell - c - 4 * r)) return cell - c - 4 * r;
    return -1;
}

static void parse(const char *s)
{
    int p, k, n;
    for (; sscanf(s, "%d:%d%n", &p, &k, &n) == 2; s += n)      /* file hỏng: bỏ mục lạ và mục đè lên nhau */
        if (p >= 0 && p < PINS && pin_at[p] < 0 && fits(p, k)) pin_at[p] = k;
}

/* Bản cũ tự xếp: lần lượt vào chỗ trống đầu tiên. Bit 8 là Tin tức, nay không còn; bit 9 là Im lặng */
static void from_mask(int mask)
{
    mask = (mask & 0xff) | (mask >> 9 & 1) << PIN_QUIET;
    for (int i = 0; i <= PIN_QUIET; i++)
        for (int k = 0; mask >> i & 1 && k < 16 && pin_at[i] < 0; k++) if (fits(i, k)) pin_at[i] = k;
}

void pin_load(void)
{
    char s[96];
    for (int i = 0; i < PINS; i++) pin_at[i] = -1;
    store_get_str("pin_cells", s, sizeof(s));
    int old = s[0] ? -1 : store_get_int("pins", -1);
    if (old >= 0) from_mask(old);
    else parse(s[0] ? s : DEFAULT);
}

void pin_set(pin_t p, int cell)
{
    char s[96] = "-";                         /* bỏ hết vẫn phải khác với chưa từng lưu */
    size_t n = 0;
    pin_at[p] = cell;
    for (int i = 0; i < PINS; i++)
        if (pin_at[i] >= 0) n += (size_t)snprintf(s + n, sizeof(s) - n, "%s%d:%d", n ? " " : "", i, pin_at[i]);
    store_set_str("pin_cells", s);
}
