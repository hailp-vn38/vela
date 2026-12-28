/* Phần dùng chung giữa các tệp của trang web. Bên ngoài dùng web.h */
#ifndef WEB_HTTP_H
#define WEB_HTTP_H
#include "civetweb.h"
#include <stddef.h>
struct cJSON;

/* Gửi phản hồi, trả lại mã HTTP. extra: các dòng "Tên: giá trị\r\n" */
int web_reply(struct mg_connection *c, int code, const char *type, const char *extra, const void *body, size_t n);
int web_reply_json(struct mg_connection *c, int code, const char *extra, const char *json);
/* Thân của yêu cầu; NULL nếu trống, dài quá hoặc không phải object JSON */
struct cJSON *web_read_json(struct mg_connection *c);
/* /api/photos...; path: phần sau "/api/photos". Đã qua đăng nhập. 0 = không phải của phần này */
int web_album(struct mg_connection *c, const char *method, const char *path);
int web_place(struct mg_connection *c, const char *method, const char *uri);      /* như web_album(), uri đầy đủ */
int web_music(struct mg_connection *c);       /* POST /api/songs, đã qua đăng nhập */
#endif
