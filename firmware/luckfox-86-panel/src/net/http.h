#ifndef HTTP_H
#define HTTP_H
#include "tcp.h"
/* POST JSON; `headers` là các dòng "Tên: giá trị\r\n". Thân phản hồi ghi vào out (kết thúc \0).
 * Trả mã HTTP, hoặc -1 nếu không kết nối được / phản hồi hỏng / dài hơn cap. */
int http_post_json(const url_t *u, const char *headers, const char *body, char *out, size_t cap, int timeout_ms);
/* GET; kết quả như trên. */
int http_get(const char *host, int port, const char *path, char *out, size_t cap, int timeout_ms);
#endif
