/* Trả lời bằng hình. Gọi lúc đang trả lời; lớp thoại tự xóa khi lượt nói kết thúc. */
#ifndef ANSWER_H
#define ANSWER_H
#include <stdbool.h>
#include <stdint.h>

void answer_init(void);
/* Số lớn trên nền tối, màu dâng từ mức `from` lên `to` (phần trăm chiều cao màn) */
void answer_level(const char *number, const char *label, uint32_t color, int from, int to);
/* Đổi cảnh màn chính sang dự báo; nội dung đặt trước ở home_data.forecast */
void answer_forecast(void);
void answer_clear(void);
bool answer_active(void);
bool answer_covers(void);                     /* đang phủ kín màn: bên dưới khỏi vẽ */
#endif
