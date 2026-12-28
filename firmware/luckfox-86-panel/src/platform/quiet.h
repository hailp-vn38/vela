/* Không làm phiền: lời nhắc thường không kêu, không làm sáng màn; tiếng ting cũng im. Báo thức và hẹn giờ vẫn reo.
 * "Mỗi đêm" thì tự bật từ giờ bắt đầu đến giờ kết thúc đã chọn (mặc định 22:00 đến 06:00);
 * bật bằng tay thì tự tắt vào giờ kết thúc kế tiếp. Gọi được từ mọi luồng */
#ifndef QUIET_H
#define QUIET_H
#include <stdbool.h>
#include <time.h>

void quiet_init(void);                        /* đọc trạng thái đã lưu */
bool quiet_at(time_t t);                      /* lúc t có im không, theo cài đặt hiện tại */
bool quiet_on(void);
time_t quiet_end(time_t now);                 /* lúc hết im; chỉ gọi khi đang bật */
/* minutes: im bao lâu, 0 = tới giờ kết thúc. Tắt giữa đêm thì thôi im hết đêm đó. false = panel chưa có giờ đúng */
bool quiet_set(bool on, int minutes, time_t now);
bool quiet_nightly(void);                     /* mặc định tắt */
void quiet_set_nightly(bool on);
void quiet_hours(int *from, int *to);         /* phút trong ngày; from > to là qua nửa đêm */
void quiet_set_hours(int from, int to);       /* 0..1439; trùng nhau thì bỏ qua */
#endif
