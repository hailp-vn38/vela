/* Ảnh phong cảnh cho màn chờ, lấy từ picsum.photos (ảnh Unsplash, dùng miễn phí). Chỉ gọi ra mạng khi đang bật.
 * Giữ một bộ nhỏ trong store_dir("scenery"), cách một lúc lại tải một ảnh mới thay ảnh cũ nhất; mất mạng thì chạy tiếp bộ đang có.
 * Gọi được từ mọi luồng. Số của ảnh luôn âm, để album_read() và album_want() phân biệt với ảnh trong album */
#ifndef SCENERY_H
#define SCENERY_H
#include <stdbool.h>
#include <stddef.h>

#define SCENERY_KEEP 12                       /* 1,5 MB mỗi ảnh */

void scenery_init(void);                      /* đọc thư mục, chưa tải gì */
void scenery_set(bool on);
bool scenery_refresh(void);                   /* thay dần cả bộ; false: đang tắt */

typedef struct { int count, left; bool failed; } scenery_t;           /* left: số ảnh còn phải tải; failed: lần tải gần nhất hỏng, sẽ tự thử lại */
scenery_t scenery_get(void);
bool scenery_has(int id);
int scenery_next(int id);                     /* ảnh cũ hơn kế tiếp, hết thì quay lại ảnh mới nhất; 0 = chưa có ảnh nào */
void scenery_path(int id, char *out, size_t cap);          /* cùng định dạng với <số>.bgr của album */
#endif
