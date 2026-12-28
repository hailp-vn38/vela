/* Phần dùng chung giữa các tệp của trang web. Bên ngoài dùng web.h */
#ifndef WEB_HTTP_H
#define WEB_HTTP_H
#include "civetweb.h"
#include <stddef.h>

/* Gửi phản hồi, trả lại mã HTTP. extra: các dòng "Tên: giá trị\r\n" */
int web_reply(struct mg_connection *c, int code, const char *type, const char *extra, const void *body, size_t n);
int web_reply_json(struct mg_connection *c, int code, const char *extra, const char *json);
/* /api/photos...; path: phần sau "/api/photos". Đã qua đăng nhập. 0 = không phải của phần này */
int web_album(struct mg_connection *c, const char *method, const char *path);
#endif
