/* Chuyển màn "mặt trời nở": màn mới nở thành đĩa tròn từ chỗ chạm, quay lại thì đĩa thu về chỗ đó.
 * Mẫu: docs/giao-dien/chuyen-man.html */
#ifndef BLOOM_H
#define BLOOM_H
#include "lvgl.h"
#include <stdbool.h>

typedef struct {
    lv_point_t at;                            /* tâm đĩa */
    uint32_t ring[2];                         /* màu vòng ngoài, vòng trong */
    uint32_t ms;
    bool open;                                /* đĩa nở ra (chặn chạm lúc đang nở); false: thu về */
    bool top;                                 /* tính cả các lớp nổi: màn chờ, màn nhắc */
} bloom_t;

lv_draw_buf_t *bloom_shot(bool top);          /* ảnh đang hiện, gọi trước khi đổi màn; NULL nếu hết bộ nhớ */
/* Gọi sau khi dựng màn mới. before: từ bloom_shot(), hàm này lo giải phóng */
void bloom_start(lv_draw_buf_t *before, const bloom_t *b);
bool bloom_running(void);
void bloom_stop(void);                        /* bỏ hiệu ứng đang chạy, hiện luôn màn mới */
#endif
