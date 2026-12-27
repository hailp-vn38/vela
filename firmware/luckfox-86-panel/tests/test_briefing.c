#include "briefing.h"
#include "reminder.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define HAS(part) do { if (!strstr(text, part)) { printf("FAIL %s:%d: thiếu \"%s\" trong \"%s\"\n", __FILE__, __LINE__, part, text); fails++; } } while (0)

static time_t when(int day, int hour, int min)               /* ngày trong tháng 12/2026 */
{
    struct tm tm = { .tm_year = 126, .tm_mon = 11, .tm_mday = day, .tm_hour = hour, .tm_min = min, .tm_isdst = -1 };
    return mktime(&tm);
}

int main(void)
{
    static wx_t w;
    char text[1024], tiny[40], date[64], lunar[160];
    int work[BRIEFING_WORK];
    time_t now = when(23, 6, 30);

    CHECK(briefing_hour(when(23, 4, 0)) && briefing_hour(when(23, 10, 59)) && !briefing_hour(when(23, 11, 0)) && !briefing_hour(when(23, 3, 59)));
    briefing_day(now, date, sizeof(date), lunar, sizeof(lunar));
    CHECK(!strcmp(date, "Thứ tư, 23/12") && !strcmp(lunar, "Rằm tháng Mười một âm lịch"));
    briefing_day(when(25, 6, 0), date, sizeof(date), lunar, sizeof(lunar));
    CHECK(!strncmp(lunar, "17 tháng Mười một âm lịch. ", strlen("17 tháng Mười một âm lịch. ")));      /* Giáng sinh */

    briefing_text(now, NULL, NULL, 0, text, sizeof(text));       /* chưa có dự báo, không có việc */
    HAS("Hôm nay là Thứ tư, ngày 23 tháng 12, tức Rằm tháng Mười một âm lịch. ");
    HAS("không có lời nhắc nào");
    CHECK(!strstr(text, "độ"));

    w.days = 2;
    w.hours = 48;
    w.day[0] = (wx_day_t){ .low = 16, .high = 22 };
    for (int i = 0; i < 48; i++) w.hour[i] = (wx_hour_t){ .temp = 17, .kind = i >= 15 && i < 19 ? WX_DRIZZLE : WX_CLOUDY };
    reminder_add(when(23, 18, 0), 0, false, "Uống thuốc");
    reminder_add(when(23, 7, 5), 0, false, "Mang ô");
    reminder_add(when(24, 6, 0), 0, false, "Ngày mai");
    reminder_add(when(23, 6, 0), 0, false, "Đã qua");
    reminder_add(when(23, 9, 0), 0, true, "Báo thức khác");
    CHECK(briefing_work(now, work) == 2 && !strcmp(reminder[work[0]].text, "Mang ô"));
    briefing_text(now, "Hà Nội", &w, 6, text, sizeof(text));
    HAS("Hà Nội bây giờ 17 độ, hôm nay từ 16 đến 22 độ. Nhiều mây. Mưa từ 15 giờ đến 19 giờ. ");
    HAS("có 2 lời nhắc. 7 giờ 5, Mang ô. 18 giờ, Uống thuốc. Chúc");

    char big[REMINDER_TEXT] = "";
    while (strlen(big) + 3 < sizeof(big)) strcat(big, "ố");
    while (reminder_count < REMINDERS) reminder_add(when(23, 20, 0), 0, false, big);
    briefing_text(now, "Hà Nội", &w, 6, text, sizeof(text));
    HAS("Và 10 việc khác. Chúc bạn một ngày tốt lành!");         /* dài nhất vẫn vừa giới hạn của server */
    briefing_text(now, "Hà Nội", &w, 6, tiny, sizeof(tiny));
    CHECK(strlen(tiny) < sizeof(tiny));
    printf(fails ? "briefing: %d lỗi\n" : "briefing: ok\n", fails);
    return fails != 0;
}
