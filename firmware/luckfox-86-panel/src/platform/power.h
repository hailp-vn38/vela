/* Khởi động lại panel, có thể kèm xóa mọi cài đặt. Chạy ở luồng nền, trả về ngay */
#ifndef POWER_H
#define POWER_H
#include <stdbool.h>

typedef enum { POWER_ON, POWER_LEAVING, POWER_FAILED } power_state_t;

/* erase: quên mọi mạng Wi-Fi rồi xóa cài đặt trong /data trước. Không quên được Wi-Fi thì dừng, chưa xóa gì.
 * Bản sim: thoát chương trình thay cho khởi động lại */
void power_restart(bool erase);
power_state_t power_state(void);
#endif
