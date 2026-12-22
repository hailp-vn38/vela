/* WebSocket client RFC 6455, không TLS. Một luồng dùng một ws_t. */
#ifndef WS_H
#define WS_H
#include "tcp.h"
#include <stdint.h>

enum { WS_CLOSED = -1, WS_NONE = 0, WS_TEXT = 1, WS_BINARY = 2 };
typedef struct { int fd; uint8_t *buf; size_t len, cap; int close_code; } ws_t;

/* `headers` như http_post_json. Trả 0 khi đã nâng cấp; mã HTTP nếu server từ chối; -1 nếu lỗi mạng. */
int ws_connect(ws_t *w, const url_t *u, const char *headers, int timeout_ms);
/* Đọc một message (đã ghép fragment, tự trả lời ping) vào w->buf, có \0 ở cuối. Trả WS_*. */
int ws_recv(ws_t *w, int timeout_ms);
int ws_send(ws_t *w, int type, const void *p, size_t n);
void ws_close(ws_t *w);
#endif
