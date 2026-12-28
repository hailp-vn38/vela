/* Kho ảnh của panel. Trình duyệt đã cắt ảnh về 720x720 nên ở đây chỉ cất điểm ảnh thô và một ảnh nhỏ JPEG cho trang web.
 * Mỗi ảnh là hai tệp <số>.bgr và <số>.jpg trong store_dir("album"); ảnh được chọn cho màn chờ có thêm tệp rỗng <số>.sel. Gọi được từ mọi luồng */
#ifndef ALBUM_H
#define ALBUM_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#define ALBUM_SIDE 720
#define ALBUM_BYTES (ALBUM_SIDE * ALBUM_SIDE * 3)          /* trong tệp: lam, lục, đỏ */
#define ALBUM_THUMB_MAX (64 * 1024)
#define ALBUM_MAX 1000
#define ALBUM_WANTED 3

void album_init(void);                        /* đọc thư mục, dọn tệp dở của lần tải bị ngắt */
int album_count(void);
int album_list(int *ids, int max);            /* mới tải lên đứng đầu */
uint32_t album_version(void);                 /* đổi khi thêm, xóa hoặc chọn ảnh */

/* Màn chờ chạy những ảnh được chọn; không chọn ảnh nào thì chạy tất cả */
bool album_choose(int id, bool on);           /* false: không có ảnh, hoặc không ghi được */
bool album_chosen(int id);
bool album_shown(int id);                     /* ảnh này có chạy ở màn chờ */
int album_next(int id);                       /* ảnh cũ hơn kế tiếp chạy ở màn chờ, hết thì quay lại ảnh mới nhất; 0 = album trống */
bool album_full(void);                        /* đủ ALBUM_MAX, hoặc bo sắp hết chỗ */

/* Thêm ảnh: begin, write nhiều lần (điểm ảnh rồi tới JPEG), end. Sau begin luôn phải gọi end */
typedef struct { int id; size_t got; FILE *file[2]; bool bad; uint8_t head[3]; } album_upload_t;
bool album_begin(album_upload_t *u);
void album_write(album_upload_t *u, const void *data, size_t n);
int album_end(album_upload_t *u);             /* số của ảnh; 0 nếu thiếu dữ liệu hoặc không ghi được, khi đó không để lại gì */
bool album_remove(int id);
size_t album_thumb(int id, uint8_t *out, size_t cap);      /* số byte JPEG; 0 = không có */

/* Ba hàm dưới nhận cả số của ảnh phong cảnh (scenery.h) */
bool album_read(int id, uint32_t *out);       /* đọc ngay trong luồng đang gọi, ALBUM_SIDE x ALBUM_SIDE điểm XRGB8888 */

/* Đọc ảnh cho giao diện bằng luồng nền. want: các ảnh sắp hiện, quan trọng trước; n = 0 thì trả lại bộ nhớ */
typedef enum { ALBUM_WAIT, ALBUM_READY, ALBUM_GONE } album_state_t;
void album_want(const int *ids, int n);
album_state_t album_photo(int id, uint32_t *out);          /* READY: đã chép như album_read() */
#endif
