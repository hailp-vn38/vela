/* Đèn nền màn hình.
 * Bo: /sys/class/backlight/backlight/brightness (PWM1, 0..max_brightness).
 * Mac: không có đèn nền -> giả lập bằng lớp phủ đen trên lv_layer_sys để vẫn thấy độ sáng đổi. */
#ifndef BACKLIGHT_H
#define BACKLIGHT_H
#include <stdbool.h>

#define BACKLIGHT_MIN 5          /* % thấp nhất người dùng gạt được (0 chỉ dùng khi nghỉ đêm) */

void backlight_init(void);       /* đọc giá trị đã lưu (khóa "brightness", mặc định 100) và áp dụng; gọi sau lv_init */
int  backlight_get(void);        /* % người dùng đã chọn */
void backlight_set(int pct, bool save);   /* đổi % người dùng chọn; save = ghi ra /data/brightness */
void backlight_apply(int pct);   /* đặt độ sáng thật tạm thời (không đổi giá trị đã chọn), 0 = tắt */
#endif
