/* Báo lỗi khi gọi trợ lý: sóng đỏ dâng từ đáy, đội Orb đã mất màu và mang hình của lỗi. Nổi trên mọi màn.
 * Lỗi người dùng phải xử lý thì sóng cao và có nút; lỗi chỉ cần gọi lại thì sóng thấp, tự rút. */
#ifndef FAULT_H
#define FAULT_H
#include <stdbool.h>

void fault_init(void);
bool fault_active(void);
#endif
