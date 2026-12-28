/* Theme Thành phố ở các màn ngoài ba màn chính: ảnh thành phố làm nền, phần có chữ thì đã làm mờ và tối, ô kính nằm trên phần mờ đó.
 * Khác glass.h: nền đã mờ sẵn nên ô kính ở đây chỉ là một lớp màu trong có viền, dời chỗ hay cuộn đều được.
 * Mỗi lúc chỉ giữ ảnh của màn đang mở, 2 MB. Mẫu: docs/giao-dien/man-theo-canh.html */
#ifndef CITY_H
#define CITY_H
#include "scene.h"

typedef struct {
    int side;                                 /* int chứ không bool: city_back() so cả struct nên không được có byte đệm. Khác 0: lấy ảnh của màn ứng dụng thay cho màn chính */
    int clear, from, dim;                     /* clear dòng đầu giữ nét, lấy từ dòng from của ảnh, phủ tối dim %; còn lại làm mờ */
    uint32_t tint;                            /* phủ lên phần mờ, opa % */
    int opa;
    scene_t at;                               /* khác SCENE_NONE: city_back() lấy cảnh này thay cho scene_screen() */
    int night;                                /* khác 0: từ dòng này là ảnh ban đêm, giữ nét (màn Lịch) */
} city_t;

bool city_on(void);
lv_draw_buf_t *city_paint(scene_t s, const city_t *look);   /* người gọi tự hủy */
/* Nền của màn đang mở, nằm dưới mọi thứ trong root. Dựng lại màn với cùng look thì dùng lại ảnh cũ; gọi lại với look khác thì đổi ảnh tại chỗ.
 * Trả về true nếu vừa dựng ảnh mới, lúc đó mới được city_frost() */
bool city_back(lv_obj_t *root, city_t look);
lv_draw_buf_t *city_picture(void);            /* ảnh của city_back(), để vẽ thêm lên; NULL nếu hết bộ nhớ */
void city_frost(int x, int y, int w, int h, int radius);     /* làm mờ một ô trong phần còn nét của ảnh, để đặt ô kính lên */
void city_free(void);                         /* gọi khi rời màn, sau khi xóa các object */

/* Trong sự kiện vẽ */
void city_draw(lv_layer_t *l);                /* vẽ lại nền trong vùng cắt: để che thứ vừa cuộn qua */
void city_water(lv_layer_t *l, int x, int y1, int w, int y2, uint32_t color);       /* tấm kính màu ngập tới y1, có vạch sáng ở mặt */
void city_pane(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t accent, bool full);      /* full: đang bật, đặc màu */
void city_shade(lv_layer_t *l, int x, int y, int w, int h, uint32_t color, int opa);                   /* mảng màu trong, opa % */
void city_car(lv_layer_t *l, int x, int y, int pct, uint32_t glow);                 /* xe bay, tâm x, y */

bool city_glass(lv_obj_t *o, uint32_t accent, bool full);    /* đổi lại được nhiều lần; false: vẫn như cũ */
lv_color_t city_glow(uint32_t accent);        /* chữ và hình mang màu riêng của ô */
#endif
