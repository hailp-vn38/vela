/* Đến giờ nhắc, hết giờ hẹn: phủ kín màn đang mở tới khi được chạm. Chuông lắc một lúc rồi đứng yên, ghi đã qua bao lâu.
 * Báo thức thì reo theo alarm.h; buổi sáng tắt nó thì mở bản tin (briefing.h). */
#ifndef ALERT_H
#define ALERT_H
#include <stdbool.h>

void alert_init(void);
void alert_reminder(const char *at, const char *text);    /* cho demo; at: giờ nhắc, "18:00" */
bool alert_active(void);
void alert_close(void);                       /* đã xem: xong lời nhắc đó; còn cái khác chưa xem thì hiện tiếp cái đó */
bool alert_snooze(int minutes);               /* như alert_close() nhưng reo lại sau; false = đã đủ hẹn giờ, chuông giữ nguyên */
/* Cái đang chờ xem, cho màn chờ. count: là hẹn giờ. Chỉ gọi khi alert_active() */
void alert_get(const char **at, const char **text, bool *count);
#endif
