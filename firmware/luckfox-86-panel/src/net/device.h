/* Định danh thiết bị và địa chỉ server (lưu ở /data) */
#ifndef DEVICE_H
#define DEVICE_H
#include <stddef.h>
#define FIRMWARE_VERSION "0.1.0"
#define SERVER_MAX 160

const char *device_id(void);                  /* MAC của wlan0, chữ thường */
const char *device_client_id(void);           /* UUID tạo một lần */
void server_address(char *out, size_t cap);   /* "192.168.1.10:8000"; rỗng nếu chưa đặt */
int  server_set_address(const char *addr);    /* -1 nếu sai dạng, -2 nếu không lưu được */
int  server_ota_url(const char *addr, char *out, size_t cap);
#endif
