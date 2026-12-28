/* Cảnh làm nền màn chính: ảnh vẽ sẵn (assets/nen) và lớp mưa chuyển động */
#ifndef SCENE_H
#define SCENE_H
#include "lvgl.h"
#include <stdbool.h>

typedef enum { SCENE_NONE, SCENE_DAY, SCENE_WET, SCENE_DUSK, SCENE_NIGHT, SCENES } scene_t;
typedef enum { THEME_BAY, THEME_TERRACE, THEME_CITY, THEMES } theme_t;                  /* lưu ở "theme" bằng số thứ tự này: đừng đổi chỗ */
typedef enum { SKY_CLEAR, SKY_CLOUDY, SKY_RAIN } sky_t;

typedef struct { const unsigned char *file; const size_t *size; } picture_t;                /* PNG hoặc JPEG */

theme_t theme_get(void);
void theme_set(theme_t t);                    /* có lưu lại; ba màn chính đổi khi được dựng lại */
picture_t theme_picture(theme_t t, scene_t s);

scene_t scene_for(int hour, sky_t sky);
scene_t scene_now(void);                      /* theo giờ và thời tiết lúc này */
scene_t scene_morning(void);                  /* ngày, hay mưa nếu trời đang xấu: cho báo thức và bản tin sáng */
void scene_enter(void);                       /* gọi trước khi dựng một màn: giữ yên cảnh cho tới lần gọi sau */
scene_t scene_screen(void);                   /* cảnh đang giữ, cho mọi màn ngoài màn chính */
uint32_t scene_mix(uint32_t a, uint32_t b, int pct);        /* pct: phần của b */
lv_color_t scene_ink(scene_t s);              /* màu chữ trên cảnh */
lv_draw_buf_t *scene_decode(const unsigned char *file, size_t size, bool alpha);   /* PNG hoặc JPEG thường; NULL nếu hỏng; tự hủy bằng lv_draw_buf_destroy */
void scene_create(lv_obj_t *root);
void scene_destroy(void);
void scene_set(scene_t s, bool rain);         /* giải nén ảnh khi đổi cảnh; mỗi lúc chỉ giữ một ảnh */
void scene_cover(bool on);                    /* khu ô đang che: khỏi vẽ mưa phía dưới nó */
#endif
