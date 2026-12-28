/* Báo lỗi khi gọi trợ lý: sóng đỏ dâng từ đáy, đội Orb đã mất màu và mang hình của lỗi. Nổi trên mọi màn.
 * Lỗi người dùng phải xử lý thì sóng cao và có nút; lỗi chỉ cần gọi lại thì sóng thấp, tự rút. */
#ifndef FAULT_H
#define FAULT_H
#include "lvgl.h"
#include <stdbool.h>

void fault_init(void);
bool fault_active(void);
/* Dựng sóng trên cover, đỉnh quầng ở `top`: hình, tên lỗi 48 px, giải thích 28 px tối đa hai dòng. Nút do nơi gọi thêm vào */
#define FAULT_HIGH 322
lv_obj_t *fault_wave(lv_obj_t *cover, int top, const char *sign, const char *name, const char *text);
void fault_button(lv_obj_t *b, bool main);       /* màu nút trên sóng, theo cảnh nền; main: nút chính, chữ sẫm */
#endif
