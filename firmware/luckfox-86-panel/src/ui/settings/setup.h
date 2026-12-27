/* Thiết lập ban đầu: Xin chào → Wi-Fi → Server → Mã đăng ký → Xong. Màn Wi-Fi và Server dùng chung với Cài đặt. */
#ifndef SETUP_H
#define SETUP_H
#include <stdbool.h>

bool setup_needed(void);                      /* chưa đặt địa chỉ server */
bool setup_running(void);                     /* đang đi theo thứ tự thiết lập, chưa tới màn Xong */

#endif
