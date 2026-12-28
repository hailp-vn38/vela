/* Mảnh giao diện dùng chung cho các màn */
#ifndef WIDGETS_H
#define WIDGETS_H
#include "fonts.h"
#include "icons.h"
#include "lvgl.h"
#include "theme.h"
lv_obj_t *lbl(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int y, const char *t);
/* như lbl, nhưng đặt theo đường chân chữ */
lv_obj_t *text_at(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int baseline, const char *t);
/* chữ tự xuống dòng, chọn cỡ lớn nhất không quá px mà vẫn vừa khung w x h; dài quá thì cắt bằng dấu ba chấm */
lv_obj_t *fit_text(lv_obj_t *p, int px, lv_color_t c, int x, int y, int w, int h, const char *t);
/* Chữ một dòng rộng quá w thì thu nhỏ dần, giữ nguyên chân chữ; không nhỏ hơn cỡ ở mức TEXT_NORMAL. Trả lại l.
 * Nhãn đổi chữ thì use_font() về cỡ gốc rồi mới gọi lại, kẻo mỗi lần gọi lại nhỏ thêm */
lv_obj_t *squeeze(lv_obj_t *l, int w);
void use_font(lv_obj_t *l, const lv_font_t *f);              /* đổi font mà giữ nguyên chân chữ của dòng đầu */
void set_text(lv_obj_t *l, const char *t);     /* chỉ vẽ lại khi chữ đổi; l có thể NULL */
void show(lv_obj_t *o, bool on);
bool finger_down(void);                       /* ngón tay còn trên màn: khoan dựng lại, kẻo mất cú chạm */
/* Chạy cb(o, from → to); trả về để đặt thêm đường cong hoặc việc làm khi xong */
lv_anim_t *animate(lv_obj_t *o, lv_anim_exec_xcb_t cb, int32_t from, int32_t to, uint32_t ms);
void set_opa(void *o, int32_t v);              /* cb cho animate: độ đậm nền */
lv_obj_t *box(lv_obj_t *p, int w, int h, lv_color_t bg);
/* bỏ màu riêng của nhãn: lấy theo màu chữ của khung chứa */
lv_obj_t *ink(lv_obj_t *l);
/* nút icon 84x84 không nền ở đầu màn */
lv_obj_t *header_btn(lv_obj_t *p, int x, int y, const char *icon, lv_event_cb_t cb);
/* nút micro để gọi khi đã tắt từ đánh thức hoặc đang phát nhạc; gọi update định kỳ, trả true nếu nút đang hiện */
lv_obj_t *wake_mic(lv_obj_t *p, int x);
bool wake_mic_update(lv_obj_t *b);
/* Đường gợn sóng (A8, tô bằng recolor) để đặt giữa mép mặt nước. Dài hơn màn một nửa bước sóng để xê dịch được */
#define WAVE_W 750
#define WAVE_H 6
const lv_image_dsc_t *wave_strip(void);
/* trong sự kiện vẽ: tô một phần của object bo góc, góc của object vẫn bo đúng */
void draw_part(lv_event_t *e, lv_color_t color, lv_opa_t opa, int radius, const lv_area_t *part);
#endif
