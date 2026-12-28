/* Thuật toán đổi lịch của Hồ Ngọc Đức, theo Jean Meeus, "Astronomical Algorithms" */
#include "lunar.h"
#include "lang.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

#define RAD (3.14159265358979323846 / 180)
#define MONTH 29.530588853
#define ZONE (7 / 24.0)

int day_number(int y, int m, int d)
{
    int a = (14 - m) / 12, yy = y + 4800 - a, mm = m + 12 * a - 3;
    return d + (153 * mm + 2) / 5 + 365 * yy + yy / 4 - yy / 100 + yy / 400 - 32045;
}

date_t day_solar(int day)
{
    int a = day + 32044, b = (4 * a + 3) / 146097, c = a - 146097 * b / 4;
    int d = (4 * c + 3) / 1461, e = c - 1461 * d / 4, m = (5 * e + 2) / 153;
    return (date_t){ .d = e - (153 * m + 2) / 5 + 1, .m = m + 3 - 12 * (m / 10), .y = 100 * b + d - 4800 + m / 10 };
}

int day_of(time_t t)
{
    struct tm tm;
    localtime_r(&t, &tm);
    return day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
}

int day_today(void)
{
    int day = day_of(time(NULL));
    return day < day_number(2024, 1, 1) ? 0 : day;
}

int day_parse(const char *s)
{
    int y, m, d, used = 0;
    if (sscanf(s, "%4d-%2d-%2d%n", &y, &m, &d, &used) != 3 || s[used] || y < 1901 || y > 2099 || m < 1 || m > 12 || d < 1) return 0;
    int day = day_number(y, m, d);
    return day_solar(day).d == d ? day : -1;
}

static double sine(double deg) { return sin(deg * RAD); }

/* Ngày có trăng mới thứ k kể từ 1/1/1900 */
static int new_moon(int k)
{
    double t = k / 1236.85, t2 = t * t, t3 = t2 * t;
    double jd = 2415020.75933 + 29.53058868 * k + 0.0001178 * t2 - 0.000000155 * t3 + 0.00033 * sine(166.56 + 132.87 * t - 0.009173 * t2);
    double m = 359.2242 + 29.10535608 * k - 0.0000333 * t2 - 0.00000347 * t3;          /* mặt trời */
    double a = 306.0253 + 385.81691806 * k + 0.0107306 * t2 + 0.00001236 * t3;         /* mặt trăng */
    double f = 21.2964 + 390.67050646 * k - 0.0016528 * t2 - 0.00000239 * t3;
    double c = (0.1734 - 0.000393 * t) * sine(m) + 0.0021 * sine(2 * m) - 0.4068 * sine(a) + 0.0161 * sine(2 * a) - 0.0004 * sine(3 * a)
             + 0.0104 * sine(2 * f) - 0.0051 * sine(m + a) - 0.0074 * sine(m - a) + 0.0004 * sine(2 * f + m) - 0.0004 * sine(2 * f - m)
             - 0.0006 * sine(2 * f + a) + 0.0010 * sine(2 * f - a) + 0.0005 * sine(2 * a + m);
    double lag = -0.000278 + 0.000265 * t + 0.000262 * t2;
    return (int)floor(jd + c - lag + 0.5 + ZONE);
}

/* Cung 30 độ của mặt trời lúc 0 giờ ngày đó: 0 = xuân phân, 9 = đông chí */
static int sun_sector(int day)
{
    double t = (day - 0.5 - ZONE - 2451545) / 36525, t2 = t * t;
    double m = 357.5291 + 35999.0503 * t - 0.0001559 * t2 - 0.00000048 * t * t2;
    double l = 280.46645 + 36000.76983 * t + 0.0003032 * t2 + (1.9146 - 0.004817 * t - 0.000014 * t2) * sine(m)
             + (0.019993 - 0.000101 * t) * sine(2 * m) + 0.00029 * sine(3 * m);
    return (int)floor((l - 360 * floor(l / 360)) / 30);
}

/* Đầu tháng Mười một âm: tháng chứa đông chí của năm y */
static int month_11(int y)
{
    int k = (int)floor((day_number(y, 12, 31) - 2415021) / MONTH), n = new_moon(k);
    return sun_sector(n) >= 9 ? new_moon(k - 1) : n;
}

/* Tháng nhuận là tháng đầu tiên sau tháng Mười một mà mặt trời không sang cung mới */
static int leap_offset(int start)
{
    int k = (int)floor((start - 2415021.076998695) / MONTH + 0.5), i = 1, last, now = sun_sector(new_moon(k + 1));
    do {
        last = now;
        i++;
        now = sun_sector(new_moon(k + i));
    } while (now != last && i < 14);
    return i - 1;
}

date_t day_lunar(int day)
{
    int y = day_solar(day).y, k = (int)floor((day - 2415021.076998695) / MONTH) + 1, start = new_moon(k);
    while (start > day) start = new_moon(--k);                     /* k chỉ là ước lượng */
    int from = month_11(y), to = from;
    date_t r = { .y = y };
    if (from >= start) from = month_11(y - 1);
    else { r.y = y + 1; to = month_11(y + 1); }
    int n = (start - from) / 29;
    r.d = day - start + 1;
    r.m = n + 11;
    if (to - from > 365) {
        int leap = leap_offset(from);
        if (n >= leap) { r.m = n + 10; r.leap = n == leap; }
    }
    if (r.m > 12) r.m -= 12;
    if (r.m >= 11 && n < 4) r.y--;
    return r;
}

int day_tet(int day)
{
    for (int y = day_solar(day).y;; y++) {
        int d = day_number(y, 1, 20);
        date_t l = day_lunar(d);
        while (l.d != 1 || l.m != 1) l = day_lunar(++d);
        if (d > day) return d;
    }
}

/* ---- tên gọi, ngày lễ ---- */

static const char *const CAN[] = { "Giáp", "Ất", "Bính", "Đinh", "Mậu", "Kỷ", "Canh", "Tân", "Nhâm", "Quý" };
static const char *const CHI[] = { "Tý", "Sửu", "Dần", "Mão", "Thìn", "Tỵ", "Ngọ", "Mùi", "Thân", "Dậu", "Tuất", "Hợi" };

const char *lunar_month(int m)
{
    static const char *const NAME[] = { "Giêng", "Hai", "Ba", "Tư", "Năm", "Sáu", "Bảy", "Tám", "Chín", "Mười", "Mười một", "Chạp" };
    return tr(NAME[m - 1]);
}

void lunar_year_name(int y, char *out, size_t cap) { snprintf(out, cap, "%s %s", tr(CAN[(y + 6) % 10]), tr(CHI[(y + 8) % 12])); }
void lunar_day_name(int day, char *out, size_t cap) { snprintf(out, cap, "%s %s", tr(CAN[(day + 9) % 10]), tr(CHI[(day + 1) % 12])); }

typedef struct { int d, m; bool off; const char *name; } event_t;
static const event_t LUNAR[] = {
    { 1, 1, true, "Mùng 1 Tết" }, { 2, 1, true, "Mùng 2 Tết" }, { 3, 1, true, "Mùng 3 Tết" }, { 15, 1, false, "Rằm tháng Giêng" },
    { 10, 3, true, "Giỗ Tổ Hùng Vương" }, { 15, 4, false, "Phật Đản" }, { 5, 5, false, "Tết Đoan Ngọ" }, { 15, 7, false, "Vu Lan" },
    { 15, 8, false, "Trung thu" }, { 23, 12, false, "Ông Công, ông Táo" }, { 0 },
};
static const event_t SOLAR[] = {
    { 1, 1, true, "Tết Dương lịch" }, { 8, 3, false, "Quốc tế Phụ nữ" }, { 30, 4, true, "Ngày Thống nhất" }, { 1, 5, true, "Quốc tế Lao động" },
    { 1, 6, false, "Quốc tế Thiếu nhi" }, { 2, 9, true, "Quốc khánh" }, { 20, 10, false, "Phụ nữ Việt Nam" },
    { 20, 11, false, "Nhà giáo Việt Nam" }, { 25, 12, false, "Giáng sinh" }, { 0 },
};

static const event_t *find(const event_t *e, date_t t)
{
    while (e->d && (e->d != t.d || e->m != t.m)) e++;
    return e->d ? e : NULL;
}

day_kind_t day_event(int day, char *out, size_t cap)
{
    date_t l = day_lunar(day), next = day_lunar(day + 1);
    const event_t *e = l.leap ? NULL : find(LUNAR, l);
    if (!e) e = find(SOLAR, day_solar(day));
    if (next.d == 1 && next.m == 1) { snprintf(out, cap, tr("Giao thừa")); return DAY_OFF; }
    if (e) { snprintf(out, cap, "%s", tr(e->name)); return e->off ? DAY_OFF : DAY_EVENT; }
    if (l.d == 15) snprintf(out, cap, tr("Rằm tháng %s"), lunar_month(l.m));
    else if (l.d == 1) snprintf(out, cap, tr("Mùng một"));
    else { out[0] = 0; return DAY_PLAIN; }
    return DAY_MOON;
}

bool day_note(int day, int today, char *out, size_t cap)
{
    char name[48];
    if (day_event(day, out, cap)) return true;
    int tet = day_tet(day);
    for (int i = 1;; i++) {
        if (i == 4 && tet - day <= 100) {     /* gần Tết thì đếm ngược, trừ khi có ngày khác ngay trước mắt */
            lunar_year_name(day_solar(tet).y, name, sizeof(name));
            snprintf(out, cap, tr("Tết %s còn %d ngày"), name, tet - day);
            return false;
        }
        day_kind_t k = day_event(day + i, name, sizeof(name));
        if (!k) continue;
        if (k == DAY_MOON && day_lunar(day + i).d == 15) name[strlen(tr("Rằm"))] = 0;      /* khỏi nhắc lại tên tháng */
        if (i == 1 && lang_get() == LANG_VI && (name[0] == 'R' || name[0] == 'M')) name[0] += 'a' - 'A';        /* rằm, mùng */
        if (i == 1) snprintf(out, cap, tr("%s là %s"), day == today ? tr("Mai") : tr("Hôm sau"), name);
        else snprintf(out, cap, tr("%s sau %d ngày"), name, i);
        return false;
    }
}
