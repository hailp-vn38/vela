/* Cảnh vịnh làm nền màn chính: ảnh vẽ sẵn (docs/giao-dien/nen) và lớp mưa chuyển động */
#ifndef SCENE_H
#define SCENE_H
#include "lvgl.h"
#include <stdbool.h>

typedef enum { SCENE_NONE, SCENE_DAY, SCENE_WET, SCENE_DUSK, SCENE_NIGHT } scene_t;
typedef enum { SKY_CLEAR, SKY_CLOUDY, SKY_RAIN } sky_t;

scene_t scene_for(int hour, sky_t sky);
lv_color_t scene_ink(scene_t s);              /* màu chữ trên cảnh */
lv_draw_buf_t *scene_decode(const unsigned char *png, size_t size, bool alpha);   /* NULL nếu hỏng; tự hủy bằng lv_draw_buf_destroy */
void scene_create(lv_obj_t *root);
void scene_destroy(void);
void scene_set(scene_t s, bool rain);         /* giải nén ảnh khi đổi cảnh; mỗi lúc chỉ giữ một ảnh */
void scene_cover(bool on);                    /* khu ô đang che: khỏi vẽ mưa phía dưới nó */
#endif
