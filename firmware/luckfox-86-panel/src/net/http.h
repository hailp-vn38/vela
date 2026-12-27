#ifndef HTTP_H
#define HTTP_H
#include "tcp.h"
#include <stdbool.h>
/* POST JSON; `headers` là các dòng "Tên: giá trị\r\n". Thân phản hồi ghi vào out (kết thúc \0).
 * Trả mã HTTP, hoặc -1 nếu không kết nối được / phản hồi hỏng / dài hơn cap. */
int http_post_json(const url_t *u, const char *headers, const char *body, char *out, size_t cap, int timeout_ms);
/* GET; kết quả như trên. */
int http_get(const char *host, int port, const char *path, char *out, size_t cap, int timeout_ms);
/* GET thân nhị phân: thêm headers như trên, độ dài thân ghi vào len. cap phải chừa chỗ cho phần đầu HTTP */
int http_get_data(const char *host, int port, const char *path, const char *headers, char *out, size_t cap, size_t *len, int timeout_ms);
/* GET thân dài: đưa từng mẩu cho sink, sink trả false thì dừng. Trả mã HTTP (khác 200 thì không gọi sink), hoặc -1 nếu đứt giữa chừng */
int http_get_stream(const url_t *u, const char *headers, bool (*sink)(void *arg, const void *data, size_t n), void *arg, int timeout_ms);
#endif
