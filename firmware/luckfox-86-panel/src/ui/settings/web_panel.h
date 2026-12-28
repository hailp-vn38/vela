/* Nối trang web (web.h) với giao diện. Chỉ gọi trên luồng LVGL */
#ifndef WEB_PANEL_H
#define WEB_PANEL_H
#include <stdbool.h>
#include <stddef.h>

void web_panel_init(void);                    /* mở trang web và đưa số liệu cho nó mỗi giây, áp dụng các mức đổi từ web */
bool panel_ip(char *out, size_t cap);         /* IP của Wi-Fi, không có thì của dây mạng; false = chưa có mạng */
bool web_address(char *out, size_t cap);      /* "http://192.168.1.88"; false = chưa vào được */
#endif
