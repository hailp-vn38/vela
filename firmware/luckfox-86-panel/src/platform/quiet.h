/* Không làm phiền: lời nhắc thường không kêu, không làm sáng màn; tiếng ting cũng im. Báo thức và hẹn giờ vẫn reo.
 * Bật bằng tay thì tự tắt lúc 6 giờ kế tiếp; "mỗi đêm" thì tự bật từ 22 giờ đến 6 giờ. Gọi được từ mọi luồng */
#ifndef QUIET_H
#define QUIET_H
#include <stdbool.h>
#include <time.h>

void quiet_init(void);                        /* đọc trạng thái đã lưu */
bool quiet_at(time_t t);                      /* lúc t có im không, theo cài đặt hiện tại */
bool quiet_on(void);
time_t quiet_end(time_t now);                 /* lúc hết im; chỉ gọi khi đang bật */
/* minutes: im bao lâu, 0 = tới 6 giờ. Tắt giữa đêm thì thôi im hết đêm đó. false = panel chưa có giờ đúng */
bool quiet_set(bool on, int minutes, time_t now);
bool quiet_nightly(void);                     /* mặc định tắt */
void quiet_set_nightly(bool on);
#endif
