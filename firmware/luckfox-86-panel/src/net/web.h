/* Trang web của panel: người trong mạng nhà mở bằng trình duyệt, nhập mã PIN đang hiện trên panel.
 * Các hàm ở đây gọi được từ mọi luồng. Phần lấy số liệu từ giao diện: src/ui/settings/web_panel.c */
#ifndef WEB_H
#define WEB_H
#include <stdbool.h>
#include <stddef.h>

#define WEB_PIN 7                             /* sáu chữ số */

typedef enum { WEB_OFF, WEB_STARTING, WEB_ON, WEB_FAILED } web_state_t;      /* FAILED: không mở được cổng, vẫn đang thử lại */

/* Thêm tệp tĩnh có sẵn trong firmware, ai cũng tải được, trình duyệt giữ một tuần. Gọi trước web_start(), dữ liệu phải còn mãi; tối đa 2 tệp */
void web_add_file(const char *uri, const char *type, const void *data, size_t size);
void web_start(void);
web_state_t web_state(void);
int web_port(void);                           /* 0 khi chưa mở được */
bool web_enabled(void);                       /* mặc định bật, lưu ở "web_on" */
void web_set_enabled(bool on);
void web_pin(char out[WEB_PIN]);              /* rỗng nếu chưa có */
bool web_new_pin(void);                       /* đổi mã, mọi trình duyệt phải nhập lại */
/* Các mức đổi từ trang web; WEB_KEEP: giữ nguyên */
#define WEB_KEEP (-1)
typedef struct { int volume, brightness, idle, saver_day, saver_night, text_size, wake_word, chime, quiet_from, quiet_to, quiet_nightly, saver_photos, saver_every, english, theme; } web_change_t;       /* idle: giây, như screensaver_idle(); text_size: 0 vừa, 1 lớn, 2 rất lớn, 3 nhỏ; theme: 0 vịnh biển, 1 ruộng bậc thang, 2 thành phố; saver_photos: 0 không, 1 album, 2 phong cảnh; saver_every: giây; quiet_from, quiet_to: phút trong ngày; các mục bật tắt: 0 hoặc 1 */
/* Luồng giao diện gọi đều đặn. true: áp dụng *out, rồi web_publish() số liệu mới; trình duyệt đang chờ bản đó */
bool web_take(web_change_t *out);
/* Lệnh từ POST /api/action, chưa kiểm tra nội dung: NULL = không có. Làm xong thì web_action_result() rồi web_publish(); người gọi xóa object */
struct cJSON *web_take_action(void);
void web_action_result(const char *error);    /* NULL = được; chuỗi phải còn mãi */
void web_publish(char *status);               /* JSON cho /api/status; do malloc, hàm này giữ luôn */
#endif
