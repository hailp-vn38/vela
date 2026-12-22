#ifndef DRM_DISP_H
#define DRM_DISP_H
#include "lvgl.h"
/* Màn hình qua DRM (2 bộ đệm + page flip theo vsync). Trả NULL nếu không được. */
lv_display_t *drm_disp_create(const char *path);
/* Thời gian trung bình mỗi khung từ lần gọi trước (vẽ / chép / chờ vsync), rồi xóa bộ đếm. */
void drm_disp_stats(char *out, int len);
/* true nếu đang hiển thị bằng DRM */
bool drm_disp_active(void);
const uint8_t *drm_disp_frame(int *w, int *h);   /* ảnh đang hiện, BGRX, stride = w*4; luồng LVGL */
/* Tự ghép 1 khung không qua LVGL: hàng y trong [top_y, top_y+H) lấy từ ảnh `top`, còn lại lấy
 * từ ảnh `bg` (cả hai XRGB8888 720x720), chép thẳng vào bộ đệm DRM ẩn rồi page flip theo vsync.
 * Dùng cho hiệu ứng trượt: mỗi khung ~3 ms thay vì ~20 ms vẽ lại bằng LVGL. */
void drm_disp_compose_slide(const uint8_t *bg, uint32_t bg_stride,
                            const uint8_t *top, uint32_t top_stride, int top_y);
/* Tự ghép 1 khung theo từng hàng: fn(y, row, ud) điền W*4 byte XRGB8888 của hàng y vào `row`
 * (RAM thường), driver chép sang bộ đệm DRM ẩn rồi page flip theo vsync. */
/* Giữ màn hình cho việc tự ghép khung: on=true -> flush của LVGL bị bỏ qua (không chép, không
 * page flip), tránh LVGL chen khung cũ vào giữa hiệu ứng. Trả số khung LVGL đã bỏ qua kể từ lần gọi trước.
 * (Tạm dừng refr timer KHÔNG đủ: lv_inv_area() tự bật lại timer.) */
uint32_t drm_disp_hold(bool on);
typedef void (*drm_row_fn)(int y, uint8_t *row, void *ud);
void drm_disp_compose_rows(drm_row_fn fn, void *ud);
#endif
