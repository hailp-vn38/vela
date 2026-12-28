/* Các ngón tay đang chạm, đọc từ sự kiện của /dev/input/event*, và cú vuốt 2 ngón. Không dùng LVGL để test được.
 * Nhận cả hai kiểu báo đa điểm của Linux: theo slot (B) và liệt kê lại từng khung (A). */
#ifndef FINGERS_H
#define FINGERS_H
#include <stdbool.h>

#define FINGERS_MAX 5
enum { SWIPE_UP, SWIPE_DOWN, SWIPE_LEFT, SWIPE_RIGHT, SWIPES, SWIPE_NONE = -1 };

/* Loại và mã sự kiện, cùng số với linux/input-event-codes.h (máy Mac không có tệp đó) */
enum { FEV_SYN = 0, FEV_KEY = 1, FEV_ABS = 3 };
enum { FSYN_REPORT = 0, FSYN_MT_REPORT = 2, FSYN_DROPPED = 3, FABS_SLOT = 0x2f, FABS_X = 0x35, FABS_Y = 0x36, FABS_ID = 0x39, FBTN_TOUCH = 0x14a };

typedef struct { int x1, y1, x2, y2; } span_t;                       /* khung bao hai ngón */
typedef struct {
    struct { bool down; int x, y; } at[FINGERS_MAX];
    int slot;
    bool placed, listed;                      /* kiểu A: ngón đang đọc đã có tọa độ; khung này có liệt kê */
    span_t from;                              /* lúc vừa đủ hai ngón */
    bool pair, spent;                         /* đang theo dõi hai ngón; đã xong hoặc đã hủy, chờ nhấc hết tay */
    bool taken;
    int swipe;
} fingers_t;                                  /* khởi tạo: { .swipe = SWIPE_NONE } */

void fingers_feed(fingers_t *f, int type, int code, int value);
bool fingers_taken(const fingers_t *f);       /* đã có ngón thứ hai: thao tác 1 ngón phải bỏ, cho tới khi nhấc hết tay */
int  fingers_swipe(fingers_t *f);             /* hướng vừa vuốt, mỗi cú chỉ trả một lần; SWIPE_NONE: không có */
#endif
