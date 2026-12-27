/* Tự cập nhật: hỏi server, tải bản mới về thư mục riêng, chờ panel rảnh rồi đổi sang bản đó.
 * Bản mới chạy thử, chưa nói chuyện được với server thì S99lvgl quay về bản cũ. Xem docs/kien-truc.md */
#ifndef UPDATE_H
#define UPDATE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define UPDATE_BUILD 65                       /* mã bản build: 64 chữ số hex */

typedef enum {
    UPDATE_OFF,                               /* bản đang chạy không được cài theo cách có hai bản: chỉ cập nhật bằng install.sh */
    UPDATE_NONE, UPDATE_CHECKING, UPDATE_DOWNLOADING,
    UPDATE_READY,                             /* đã tải xong, chờ update_install() */
    UPDATE_UNREACHABLE,                       /* không hỏi được server */
    UPDATE_FAILED                             /* tải hoặc cài hỏng */
} update_state_t;

void update_start(void);
void update_check(void);                      /* hỏi ngay thay vì chờ tới lượt */
update_state_t update_state(int *percent);
/* Thân của mọi request POST /voice/ota/ */
void update_request(char *out, size_t cap);
/* Lúc UPDATE_READY và panel rảnh: đặt bản mới làm bản chạy. true: phải thoát ngay để S99lvgl chạy nó */
bool update_install(void);

/* Phần đọc phản hồi, tách ra để test */
typedef struct { char name[16], url[400], sha256[65]; int64_t size; } update_file_t;
typedef struct { char build[UPDATE_BUILD]; int count; update_file_t file[2]; } update_offer_t;
/* false: không có bản mới, hoặc lời mời không dùng được */
bool update_parse(const char *json, update_offer_t *o);
#endif
