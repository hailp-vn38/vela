/* Phần chạm vào sóng của wifi.c: bản cho bo (wifi_board.c, gọi wpa_cli) và bản giả trên máy tính (wifi_sim.c).
 * Chỉ luồng nền của wifi.c gọi, nên hàm nào cũng được phép chờ lâu */
#ifndef WIFI_RADIO_H
#define WIFI_RADIO_H
#include "wifi.h"

void radio_start(void);
void radio_status(wifi_status_t *s);
int radio_scan(wifi_net_t *out, wifi_status_t *now);   /* tối đa WIFI_MAX_NETS mạng, mạnh trước; now: trạng thái đọc ngay sau khi quét */
void radio_connect(const char *ssid, const char *psk);        /* psk = NULL: mạng mở hoặc đã lưu. Báo kết quả bằng wifi_report() */
void radio_forget(const char *ssid);

/* wifi.c nhận lại */
void wifi_report(wifi_op_t o, const char *fmt, ...);
void wifi_set_status(const wifi_status_t *s);

/* Riêng cho bo */
int wifi_run(char *const argv[], char *out, size_t cap);      /* chạy argv không qua shell, gom stdout vào out; trả mã thoát, -1 nếu lỗi */
void wifi_events_start(void);                                 /* ghi sự kiện của wpa_supplicant ra /tmp/wifi_events.log */
#endif
