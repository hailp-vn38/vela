#ifndef TCP_H
#define TCP_H
#include <stddef.h>

typedef struct { char scheme[8]; char host[128]; int port; char path[256]; } url_t;

/* "ws://host[:port][/path]" hoặc "http://...". Trả 0, hoặc -1 nếu sai dạng / không phải ws, http. */
int url_parse(const char *s, url_t *u);

/* Mở kết nối TCP có giới hạn thời gian. Trả fd (chế độ chặn), -1 nếu lỗi. */
int tcp_dial(const char *host, int port, int timeout_ms);
int tcp_send_all(int fd, const void *p, size_t n);
#endif
