/* Wi-Fi: quét, kết nối (có/không mật khẩu), quên mạng, trạng thái. Chạy nền, an toàn đa luồng. */
#ifndef WIFI_H
#define WIFI_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define WIFI_MAX_NETS 24
#define WIFI_SSID_MAX 64

typedef struct { char ssid[WIFI_SSID_MAX]; int signal, freq; bool secured, saved, current; } wifi_net_t;
typedef struct { char state[24]; char ssid[WIFI_SSID_MAX]; char ip[20]; int signal; bool connected; } wifi_status_t;
typedef enum { WIFI_IDLE, WIFI_SCANNING, WIFI_CONNECTING, WIFI_OK, WIFI_FAIL, WIFI_BAD_PASS } wifi_op_t;

void wifi_start(void);
/* Mạng đang nối, đọc lại mỗi 3 giây ở luồng nền nên gọi từ giao diện không phải chờ. ssid, dbm có thể NULL */
bool wifi_link(char *ssid, size_t cap, int *dbm);
void wifi_scan(void);
void wifi_connect(const char *ssid, const char *psk);   /* psk = NULL: mạng mở hoặc mạng đã lưu */
void wifi_forget(const char *ssid);
bool wifi_forget_all(void);              /* chờ xong mới trả về: đừng gọi từ luồng giao diện */
uint32_t wifi_version(void);
int  wifi_get(wifi_net_t *out, int max, wifi_status_t *st, wifi_op_t *op, char *msg, int msglen);
void wifi_clear_result(void);            /* đã hiển thị kết quả kết nối: về trạng thái rảnh */
#endif
